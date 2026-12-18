# SPEC-0003 — Debug console

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Console |
| Criada em | 2026-12-18 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O desenvolvedor precisa ver a saída do app (`print`, `debugPrint`, `dart:developer log`, erros do Flutter) com filtros que o Debug Console do VS Code não oferece, e avaliar expressões sem pausar o app.

## 2. Objetivo

Para a sessão ativa, o Flask mostra em tempo real toda a saída do isolate principal, com origem, nível, horário e erro estruturado. O usuário filtra por nível, origem e texto, abre no VS Code a linha de um frame do stack trace e avalia expressões Dart no contexto da biblioteca raiz do app.

## 3. Fora de escopo

- Espelhar o Debug Console do VS Code (mensagens da ferramenta `flutter`, DAP `output`).
- Avaliação no contexto de um frame pausado (exige controle de execução).
- Persistir o console em disco ou exportar.
- Logs nativos do dispositivo (logcat, os_log).

## 4. Termos novos

Nenhum. Usa: Entrada de log, Origem do log, Avaliação, Localização de código.

## 5. Modelo de domínio

**Value object `LogEntry`**

- Campos: `sequence` (monotônico por sessão), `timestamp`, `isolate`, `source: LogSource`, `level: LogLevel`, `loggerName?`, `message`, `error?`, `stackTrace?: List<StackFrame>`.
- `LogLevel` segue os valores de `package:logging`: `finest(300)`, `finer(400)`, `fine(500)`, `config(700)`, `info(800)`, `warning(900)`, `severe(1000)`, `shout(1200)`. Mapeamento: `stdout` → `info`; `stderr` → `severe`; `logging` → o nível informado, arredondado para baixo ao valor conhecido mais próximo; `flutterError` → `severe`.
- `StackFrame`: texto original + `SourceLocation?` quando o frame tem `file:` ou `package:` com linha.

**Agregado `ConsoleLog`** (um por sessão)

- Buffer circular de no máximo **20 000** entradas. Ao exceder, descarta a mais antiga e incrementa `droppedCount`.
- Invariante: entradas ordenadas por `sequence`; `sequence` nunca se repete.
- Eventos: `LogEntryAppended`, `ConsoleCleared`.

**Entidade `Evaluation`**

- Campos: `expression`, `state` ∈ {`running`, `succeeded`, `failed`}, `resultText?`, `errorText?`.
- Invariante: expressão vazia ou só espaços é rejeitada.

**Domain service `StackTraceParser`**: converte o texto de um stack trace Dart em `List<StackFrame>`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Coletar saída | `SessionConnected` | `streamListen` em `Stdout`, `Stderr`, `Logging`, `Extension` |
| Anexar entrada | Evento de stream | `LogEntryAppended` |
| Filtrar | Usuário | Read model filtrado; buffer intacto |
| Limpar | Usuário | `ConsoleCleared`; buffer vazio |
| Abrir frame no editor | Usuário clica num frame com localização | Publica `SourceLocationRequested` (SPEC-0001 executa) |
| Avaliar expressão | Usuário | `evaluate` no isolate principal |

## 7. Contratos externos

| Origem | Stream | Evento VM | Conversão |
|---|---|---|---|
| `stdout` | `Stdout` | `WriteEvent`, `bytes` em base64 | Decodifica UTF-8; quebra por `\n`; uma entrada por linha |
| `stderr` | `Stderr` | `WriteEvent` | Idem |
| `logging` | `Logging` | `Logging`, `logRecord` | `message`, `level`, `loggerName`, `error`, `stackTrace` vêm como `InstanceRef`; strings truncadas são completadas com `getObject` até 64 KiB |
| `flutterError` | `Extension` | `extensionKind == 'Flutter.Error'` | `extensionData` traz o erro estruturado; `description` vira `message`, `renderedErrorText` vira `error` |

Avaliação: `getIsolate(mainIsolate)` → `rootLib.id` → `evaluate(isolateId, rootLib.id, expression, disableBreakpoints: true)`. Resultado `InstanceRef` é exibido pelo `valueAsString` (ou `classRef.name` + `id` se não houver). `ErrorRef` ou exceção RPC viram `failed`. Timeout: 5 s.

## 8. Interface

- Lista virtualizada com coluna de horário (`HH:mm:ss.SSS`), indicador de nível por cor, origem, logger e mensagem.
- Erros e entradas com stack trace se expandem; frames com localização são clicáveis.
- Filtros: nível mínimo, origens (múltipla escolha), texto (substring, sem diferenciar maiúsculas).
- "Seguir o fim" ligado por padrão; desliga sozinho quando o usuário rola para cima.
- Aviso "N entradas antigas descartadas" quando `droppedCount > 0`.
- Campo de avaliação no rodapé, com histórico navegável por seta para cima/baixo (sessão atual, até 100 itens).
- Estado vazio: "Nenhuma saída ainda."

## 9. Requisitos não funcionais

- Evento de stream até a linha visível: p95 abaixo de 200 ms.
- Sustenta 2 000 entradas por segundo por 10 s sem travar a interface (lotes de no máximo 16 ms por frame).
- Filtro sobre 20 000 entradas responde em menos de 100 ms.

## 10. Critérios de aceite

- **CA-01** — Dado o `sample_app`, quando ele executa `print('olá')`, então aparece uma entrada `stdout`, nível `info`, mensagem `olá`.
- **CA-02** — Dado um `WriteEvent` com `"a\nb\n"`, então surgem duas entradas, `a` e `b`, com `sequence` consecutivas.
- **CA-03** — Dado `log('x', name: 'auth', level: 1000)`, então a entrada tem origem `logging`, logger `auth`, nível `severe`.
- **CA-04** — Dado `log('x', level: 850)`, então o nível é `info`.
- **CA-05** — Dado um overflow de layout no `sample_app`, então aparece uma entrada `flutterError` nível `severe` com o texto do erro.
- **CA-06** — Dado um stack trace com `package:sample_app/main.dart:42:7`, então o frame tem `SourceLocation(line: 42, column: 7)` e clicar nele publica `SourceLocationRequested`.
- **CA-07** — Dadas 20 001 entradas, então o buffer tem 20 000, a primeira foi descartada e `droppedCount = 1`.
- **CA-08** — Dado o filtro "nível mínimo `warning`", então entradas `info` somem da lista e voltam ao remover o filtro.
- **CA-09** — Dada a expressão `1 + 1`, quando avaliada, então o resultado é `2`.
- **CA-10** — Dada a expressão `naoExiste`, então a avaliação é `failed` com a mensagem de erro do compilador.
- **CA-11** — Dada uma expressão vazia, então nenhuma chamada ao VM Service é feita.
- **CA-12** — Dado "Limpar", então o buffer fica vazio e novas entradas continuam chegando.
