# SPEC-0002 — Anexação à sessão de debug

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-18 |
| Depende de | SPEC-0001 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Com a URI do VM Service recebida pela bridge, o Flask precisa se conectar ao app alvo, conhecer seus isolates e manter esse estado atualizado em tempo real, sem interferir no debugger do VS Code. Todas as ferramentas (console, network, CPU, memória, performance) dependem disso.

## 2. Objetivo

Cada sessão do IDE com URI de VM Service vira uma **sessão de debug** no Flask, que se conecta automaticamente, identifica o modo de build e o isolate principal, acompanha isolates nascendo, morrendo e sendo recarregados, e se desconecta quando a sessão termina. O usuário escolhe qual sessão está ativa quando há mais de uma.

## 3. Fora de escopo

- Controle de execução (pause, resume, step, breakpoints, kill): proibido no Flask.
- Hot reload e hot restart disparados pelo Flask.
- Anexação manual por URI digitada.
- Inspeção de isolates que não sejam o principal (as ferramentas operam no isolate principal no MVP; outros isolates aparecem só na lista).

## 4. Termos novos

Nenhum. Usa: Sessão de debug, Sessão ativa, App alvo, VM Service, URI do VM Service, Modo de build, Isolate, Isolate principal, Stream, Controle de execução.

## 5. Modelo de domínio

**Value object `VmServiceUri`**

- Aceita esquemas `ws`, `wss`, `http`, `https`. Normaliza para `ws(s)://host:porta/<auth>/ws`.
- Invariante: o host é `127.0.0.1`, `localhost` ou `::1`. Qualquer outro host é rejeitado na criação.

**Agregado `DebugSession`**

- Campos: `sessionId`, `name`, `workspaceFolder?`, `uri?: VmServiceUri`, `state`, `buildMode?`, `isolates: Map<String, IsolateRef>`, `mainIsolate?`, `failureReason?`.
- Estados:

```mermaid
stateDiagram-v2
    [*] --> Discovered: IdeSessionStarted
    Discovered --> Connecting: VmServiceUriReceived
    Connecting --> Connected: handshake ok
    Connecting --> Failed: erro ou timeout 10 s
    Connected --> Disconnected: IdeSessionEnded ou socket fechado
    Failed --> Disconnected: IdeSessionEnded
    Discovered --> Disconnected: IdeSessionEnded
    Disconnected --> [*]
```

- Invariantes:
  - `mainIsolate`, quando presente, está em `isolates`.
  - Isolate principal = o isolate não-sistema cujo nome é `main`; se não houver, o primeiro isolate não-sistema a iniciar.
  - Um `DebugSession` em `Disconnected` não volta a outro estado. Uma nova sessão do IDE gera um novo `DebugSession`.
- Eventos: `SessionDiscovered`, `SessionConnected(sessionId, buildMode, mainIsolate)`, `SessionConnectionFailed(sessionId, reason)`, `IsolateStarted`, `IsolateExited`, `IsolateReloaded`, `MainIsolateChanged`, `SessionDisconnected`.

**Sessão ativa** (estado da aplicação, não do domínio): no máximo uma; quando a sessão ativa desconecta, a mais recente ainda conectada vira ativa.

**Retenção:** sessões `Disconnected` continuam listadas, com seus dados de ferramentas, até o usuário removê-las ou até existirem mais de 10 sessões desconectadas (a mais antiga sai).

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Descobrir sessão | `IdeSessionStarted` | Cria `DebugSession` em `Discovered` |
| Conectar | `VmServiceUriReceived` | Valida URI, conecta, executa o handshake |
| Acompanhar isolates | Eventos do stream `Isolate` | `IsolateStarted`, `IsolateExited`, `IsolateReloaded`, `MainIsolateChanged` |
| Desconectar | `IdeSessionEnded` ou fechamento do socket | Fecha a conexão, `SessionDisconnected` |
| Selecionar sessão ativa | Usuário | Ferramentas passam a mostrar a sessão escolhida |
| Remover sessão | Usuário, em sessão desconectada | Sessão e seus dados saem da memória |

## 7. Contratos externos

Porta `VmServiceGateway` (aplicação), implementada com `package:vm_service` na infraestrutura.

Handshake, nesta ordem:

1. Abrir WebSocket na URI normalizada.
2. `getVersion` — registrar versão do protocolo.
3. `getVM` — lista de isolates (`isolates`, ignorando `systemIsolates`).
4. `streamListen('Isolate')`.
5. `getIsolate(mainIsolate)` — confirma que o isolate existe e está executável.
6. Modo de build: `debug` se a extensão de serviço `ext.flutter.debugPaint` estiver registrada no isolate principal; caso contrário `profile`.

Lista de métodos que o Flask **nunca** chama, em nenhum contexto: `pause`, `resume`, `addBreakpoint`, `addBreakpointWithScriptUri`, `addBreakpointAtEntry`, `removeBreakpoint`, `setBreakpointState`, `setExceptionPauseMode`, `setIsolatePauseMode`, `kill`, `reloadSources`, `requestHeapSnapshot` (este último até spec própria).

A infraestrutura expõe um `VmServiceClient` por sessão que todas as ferramentas compartilham; cada contexto cria seu adaptador sobre ele. Fechar a sessão fecha o cliente.

## 8. Interface

- Barra lateral com a lista de sessões: nome, dispositivo/pasta, modo de build e um status pill (`Conectando`, `Conectada`, `Falhou`, `Encerrada`).
- Sessão com falha mostra o motivo e não oferece "tentar de novo" (o usuário reinicia pelo VS Code).
- Estado vazio: "Nenhum app em execução. Rode seu app Flutter pelo VS Code (F5)."
- Detalhes da sessão ativa: modo de build, versão do protocolo do VM Service, lista de isolates com o principal marcado.

## 9. Requisitos não funcionais

- Do `VmServiceUriReceived` ao `SessionConnected`: p95 abaixo de 1 s com o app em simulador local.
- Timeout de handshake: 10 s.
- Queda do socket de uma sessão não afeta outras sessões.
- Nenhuma chamada da lista proibida aparece no tráfego do Flask (verificado por teste que envolve o cliente e falha se ela for chamada).

## 10. Critérios de aceite

- **CA-01** — Dado `VmServiceUri` com host `192.168.0.10`, então a criação falha e a sessão vai para `Failed` com motivo "host não local".
- **CA-02** — Dadas URIs `http://127.0.0.1:5000/abc=/` e `ws://127.0.0.1:5000/abc=/ws`, então ambas normalizam para `ws://127.0.0.1:5000/abc=/ws`.
- **CA-03** — Dado `fixtures/sample_app` rodando em debug, quando a URI chega, então a sessão vai para `Connected` com `buildMode = debug` e `mainIsolate.name = main`.
- **CA-04** — Dado o mesmo app em profile, então `buildMode = profile`.
- **CA-05** — Dada uma URI que não responde, então após 10 s a sessão vai para `Failed`.
- **CA-06** — Dada uma sessão conectada, quando o usuário faz hot restart no VS Code, então o Flask emite `IsolateExited` do isolate antigo, `IsolateStarted` do novo e `MainIsolateChanged`, sem passar por `Disconnected`.
- **CA-07** — Dada uma sessão conectada, quando o usuário faz hot reload, então o Flask emite `IsolateReloaded`.
- **CA-08** — Dada uma sessão conectada, quando o VS Code encerra o debug, então a sessão vai para `Disconnected` e o socket é fechado.
- **CA-09** — Dadas duas sessões conectadas, quando a ativa desconecta, então a outra vira ativa.
- **CA-10** — Dado um ciclo completo conectar → hot reload → hot restart → encerrar, então nenhum método da lista proibida foi chamado.
- **CA-11** — Dado o VS Code parado num breakpoint, então a sessão no Flask continua `Connected` e o app continua pausado (o Flask não o retoma).
- **CA-12** — Dadas 11 sessões desconectadas, então só as 10 mais recentes continuam listadas.
