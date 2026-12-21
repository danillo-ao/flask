# SPEC-0019 — Modo de build detectado depois da conexão

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-20 |
| Depende de | SPEC-0002 |
| Altera | SPEC-0002 |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A [SPEC-0002](SPEC-0002-debug-session-attachment.md), seção 7, passo 6, decide o modo de build uma única vez, no handshake. A sessão é `debug` se `ext.flutter.debugPaint` já estiver registrada no isolate principal, e `profile` se não estiver.

O framework só registra as extensões de serviço quando o binding do Flutter inicializa. O VS Code passa a URI do VM Service logo no começo do debug, muitas vezes com o isolate ainda pausado no início, antes do `runApp`. Nesse caso o Flask conecta antes do registro, marca a sessão como `profile` e nunca corrige. As ferramentas que exigem debug ficam travadas na mensagem "só funciona em modo debug": o Flutter inspector, a performance de frames e o CPU profiler. Isso acontece mesmo com o app rodando em debug.

## 2. Objetivo

Uma sessão em debug é reconhecida como debug mesmo quando o Flask conecta antes de o framework registrar as extensões de serviço.

## 3. Fora de escopo

- Voltar de `debug` para `profile`. Um app em profile nunca registra `ext.flutter.debugPaint`, então a transição não existe.
- Mudar como cada ferramenta se comporta em debug ou em profile.
- Esperar as extensões no handshake. O handshake continua como na SPEC-0002 e conecta sem atraso.

## 4. Termos novos

| Termo | Nome no código | Contexto | Definição |
|---|---|---|---|
| Modo de build alterado | `BuildModeChanged` | Session | Evento publicado quando uma sessão conectada como `profile` passa a `debug`, porque o framework registrou `ext.flutter.debugPaint` depois do handshake. |

## 5. Modelo de domínio

`DebugSession` ganha uma transição: em `Connected` com `buildMode = profile`, ao saber que `ext.flutter.debugPaint` foi registrada no isolate principal, passa a `buildMode = debug` e emite `BuildModeChanged { sessionId, buildMode: debug }`.

- O registro dessa extensão em outro isolate é ignorado.
- Com `buildMode = debug`, o registro dessa extensão (de novo, como num hot restart) não emite nada.
- Fora de `Connected`, o registro dessa extensão não emite nada.

## 6. Casos de uso

| Caso | Gatilho | Efeito |
|---|---|---|
| Detectar o modo debug tardiamente | Evento `ServiceExtensionAdded` no stream `Isolate`, com `extensionRPC = ext.flutter.debugPaint`, no isolate principal | `BuildModeChanged`; a barra lateral e as ferramentas passam a tratar a sessão como debug |
| Começar o trabalho que só existe em debug | `BuildModeChanged` | Cada contexto que, ao receber `Connected` em debug, começa algo só de debug faz o mesmo agora. Hoje é o Flutter inspector, que carrega a árvore de widgets (SPEC-0009). |

## 7. Contratos externos

Sem chamada nova. O stream `Isolate`, que a SPEC-0002 já escuta, entrega o evento `ServiceExtensionAdded` com os campos `isolate.id` e `extensionRPC`.

## 8. Interface

Sem tela nova. O modo de build na barra lateral e nos detalhes da sessão muda de "profile" para "debug". As abas que mostravam "só funciona em modo debug" passam a mostrar a ferramenta, sem o usuário trocar de aba nem reconectar.

## 9. Requisitos não funcionais

Do `ServiceExtensionAdded` ao `BuildModeChanged`: menos de 100 ms.

## 10. Critérios de aceite

- **CA-01** — Dada uma sessão conectada como `profile`, quando chega `ServiceExtensionAdded` com `ext.flutter.debugPaint` no isolate principal, então a sessão passa a `buildMode = debug` e o Flask publica `BuildModeChanged`.
- **CA-02** — Dada uma sessão conectada como `profile`, quando chega `ServiceExtensionAdded` com outra extensão, ou com `ext.flutter.debugPaint` em outro isolate, então o modo continua `profile` e nada é publicado.
- **CA-03** — Dada uma sessão já em `debug`, quando chega `ServiceExtensionAdded` com `ext.flutter.debugPaint`, então nada é publicado.
- **CA-04** — Dada uma sessão do inspector conectada como `profile`, quando chega `BuildModeChanged` para `debug`, então a árvore de widgets é carregada.
- **CA-05** — Dado o `fixtures/sample_app` iniciado pelo VS Code em debug com o Flask já aberto, quando o app termina de subir, então a sessão mostra o modo "debug" e a aba Flutter Inspector mostra a árvore.
