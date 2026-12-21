# SPEC-0017 — Call stack de isolates pausados

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Call Stack |
| Criada em | 2026-12-19 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Quando o VS Code para o app num breakpoint ou exceção, o desenvolvedor quer ver o call stack completo, inclusive a cadeia assíncrona (`await`) que levou até ali, e as variáveis de cada frame, ao lado das outras ferramentas do Flask. O VM Service só entrega o stack de um isolate pausado; a pausa é sempre do VS Code (controle de execução é exclusivo dele).

## 2. Objetivo

Sempre que um isolate da sessão ativa estiver pausado, o Flask mostra o motivo da pausa, o call stack (preferindo a cadeia causal assíncrona), as variáveis do frame selecionado com objetos expansíveis, e abre no VS Code a linha de qualquer frame. Quando o isolate retoma, a tela volta ao estado "em execução". O Flask nunca pausa, retoma nem avança o app.

## 3. Fora de escopo

- Pausar, retomar, step, breakpoints (proibidos pela SPEC-0002).
- Stack de isolate em execução (o VM Service não fornece).
- Avaliar expressões no contexto de um frame.
- Alterar valores de variáveis.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Call stack | `CallStack` | Frames de um isolate pausado, do mais recente para o mais antigo. |
| Frame do stack | `StackFrameView` | Função, localização e variáveis de um nível do call stack. |
| Cadeia assíncrona | `asyncCausalFrames` | Call stack que segue as continuações de `await`, com marcadores de fronteira assíncrona. |
| Motivo da pausa | `PauseReason` | Por que o isolate parou: `breakpoint`, `exception`, `interrupted`, `start`, `exit`, `postRequest`. |

## 5. Modelo de domínio

**Value object `StackFrameView`**: `index`, `kind` ∈ {`regular`, `asyncSuspensionMarker`, `asyncCausal`}, `functionName`, `location?: SourceLocation`, `variables: List<Variable>`.

**Value object `Variable`**: `name`, `display` (texto curto), `objectId?` (para expansão), `kind` do `InstanceRef`.

**Agregado `PausedIsolates`** (um por sessão)

- Campos: `paused: Map<IsolateId, (reason, exception?: Variable, stack?: List<StackFrameView>, truncated: bool)>`, `selected?: (IsolateId, frameIndex)`.
- Invariantes:
  - Um isolate só está em `paused` entre um evento de pausa e o `Resume` (ou o fim do isolate).
  - Stack recebido depois de um `Resume` do mesmo isolate é descartado (corrida entre pedido e retomada).
  - Se o isolate tem `asyncCausalFrames`, eles são exibidos; senão, `frames`.
- Eventos: `IsolatePaused`, `CallStackLoaded`, `IsolateResumed`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Registrar pausa | Stream `Debug`, eventos `PauseBreakpoint`, `PauseException`, `PauseInterrupted`, `PauseStart`, `PauseExit`, `PausePostRequest` | `IsolatePaused`; busca o stack |
| Pausas existentes ao conectar | `SessionConnected` | Para cada isolate com `pauseEvent` de pausa em `getIsolate`, mesmo efeito |
| Registrar retomada | `Resume`, `IsolateExit` | `IsolateResumed`; remove do mapa |
| Selecionar frame | Usuário | Mostra variáveis |
| Expandir variável | Usuário | `getObject`; mostra campos ou elementos |
| Abrir no editor | Usuário clica num frame com localização | `SourceLocationRequested` |

## 7. Contratos externos

| Chamada | Uso |
|---|---|
| `streamListen('Debug')` | Eventos de pausa e `Resume` (o stream é compartilhado pelo `VmServiceClient`) |
| `getStack(isolateId, limit: 200)` | `frames`, `asyncCausalFrames`, `truncated`; cada `Frame` tem `kind`, `code.name`/`function.name`, `location` e `vars` (`BoundVariable` com `name` e `value`) |
| `getObject(isolateId, scriptId)` | Converte `tokenPos` em linha e coluna quando `location.line` não vier preenchido (cache por script) |
| `getObject(isolateId, objectId, offset, count: 100)` | Expansão de variável: campos de instância, elementos de listas e mapas em páginas de 100 |

`getStack` com erro "isolate must be paused" (código 106) é tratado como retomada já acontecida. Nenhum método da lista proibida da SPEC-0002 é usado.

## 8. Interface

- Tela "Call Stack". Em execução: "Nenhum isolate pausado. Pause pelo VS Code (breakpoint ou exceção) para ver o stack aqui."
- Pausado: lista de isolates pausados com motivo (e o isolate da última pausa selecionado); para exceção, a exceção no topo, expansível.
- Lista de frames: função e `arquivo:linha`; marcadores assíncronos como separadores "aguardando (async)"; frames do SDK e de pacotes esmaecidos; aviso quando `truncated`.
- Variáveis do frame: árvore nome/valor; objetos expansíveis; páginas de "mais 100".
- Duplo clique num frame com localização abre no VS Code.

## 9. Requisitos não funcionais

- Do evento de pausa ao stack visível: p95 abaixo de 300 ms com o app em simulador local.
- Uma pausa não dispara mais de um `getStack` por isolate.

## 10. Critérios de aceite

- **CA-01** — Dado um `PauseBreakpoint` no isolate `i1`, então `getStack(i1, limit: 200)` é chamado uma vez e `CallStackLoaded` é emitido.
- **CA-02** — Dado um stack com `frames` e `asyncCausalFrames`, então os frames exibidos são os de `asyncCausalFrames`.
- **CA-03** — Dado um frame `AsyncSuspensionMarker`, então ele vira um `StackFrameView` com `kind = asyncSuspensionMarker`.
- **CA-04** — Dado um `Resume` de `i1` antes da resposta do `getStack`, então a resposta é descartada e `i1` não aparece como pausado.
- **CA-05** — Dado `getStack` com erro 106, então `i1` é removido de `paused` sem erro na interface.
- **CA-06** — Dado um frame com `location.tokenPos` e sem `line`, então a linha vem da `tokenPosTable` do script, e o script é buscado uma única vez para vários frames.
- **CA-07** — Dado uma variável `List` com 250 elementos, então a primeira expansão chama `getObject` com `offset: 0, count: 100`.
- **CA-08** — Dado um isolate já pausado quando a sessão conecta, então seu stack é carregado sem esperar novo evento.
- **CA-09** — Dado o `sample_app` parado num breakpoint pelo VS Code, então o Flask mostra o frame da linha do breakpoint e o app continua pausado.
- **CA-10** — Dado um ciclo pausa → visualização → expansão de variáveis → retomada pelo VS Code, então nenhum método da lista proibida da SPEC-0002 foi chamado.
- **CA-11** — Dado um clique duplo num frame `package:sample_app/main.dart:42:7`, então `SourceLocationRequested` sai com linha 42 e coluna 7.
