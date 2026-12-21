# SPEC-0011 — Logging estruturado

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Console |
| Criada em | 2026-12-19 |
| Depende de | SPEC-0003 |
| Altera | SPEC-0003 (seções 5, 6, 7 e 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O console da [SPEC-0003](SPEC-0003-debug-console.md) mostra a saída de texto do isolate principal. Falta o que o DevTools chama de "Logging": ver o que acontece **em todos os isolates**, ver eventos que não são texto (coletas de lixo, navegação do Flutter, eventos `postEvent` do próprio app) e abrir um registro para inspecionar o objeto de erro e os campos estruturados, não só o texto.

## 2. Objetivo

O console passa a coletar de todos os isolates da sessão e ganha duas origens novas: `gc` e `extension`. Cada entrada abre um painel de detalhes com todos os campos estruturados; objetos Dart (o `error` de um `log`, por exemplo) são expansíveis campo a campo. O usuário filtra também por isolate e por logger.

## 3. Fora de escopo

- `Flutter.Frame` e `Flutter.RebuiltWidgets` como entradas de log (pertencem a Performance; seriam ruído).
- Retenção configurável pelo usuário (continua 20 000).
- Exportar ou persistir logs.
- Logs nativos do dispositivo.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Evento de extensão | `ExtensionEvent` | Evento do stream `Extension` com `extensionKind` e `extensionData`, emitido pelo framework ou pelo app via `postEvent`. |

O termo **Origem do log** passa a incluir `gc` e `extension`.

## 5. Modelo de domínio

Altera a SPEC-0003, seção 5:

- `LogSource` ganha `gc` e `extension`. Mapeamento de nível: `gc` → `fine`; `extension` → `info`.
- `LogEntry` ganha `details: StructuredValue?`: árvore de pares nome/valor. Para `logging`, contém `level`, `loggerName`, `sequenceNumber`, `time`, `error`, `stackTrace` e `zone`; valores que são objetos Dart guardam a referência (`objectId`) para expansão sob demanda. Para `extension`, é o `extensionData` como JSON. Para `gc`, `reason` e os dados de cada espaço (`new`, `old`).
- Mensagem de `extension`: `extensionKind`. Mensagem de `gc`: `GC (<reason>)` com a variação de uso de heap.
- Invariante nova: `isolate` está sempre presente; entradas de isolates encerrados continuam no buffer.

**Value object `ConsoleFilter`** (altera o da SPEC-0003): ganha `isolates: Set<IsolateId>` (vazio = todos) e `loggers: Set<String>` (vazio = todos).

## 6. Casos de uso

Altera a SPEC-0003, seção 6:

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Coletar saída | `SessionConnected` | `streamListen` em `Stdout`, `Stderr`, `Logging`, `Extension`, `GC`; eventos de todos os isolates são aceitos |
| Anexar entrada | Evento de stream | `LogEntryAppended` |
| Abrir detalhes | Usuário seleciona entrada | Mostra `details` |
| Expandir objeto | Usuário expande um valor com `objectId` | `getObject` no isolate da entrada; mostra campos |

## 7. Contratos externos

Altera a SPEC-0003, seção 7: adiciona as linhas abaixo e remove a restrição ao isolate principal.

| Origem | Stream | Evento VM | Conversão |
|---|---|---|---|
| `gc` | `GC` | `GC`, com `reason`, `new` e `old` | Uma entrada por evento |
| `extension` | `Extension` | qualquer `extensionKind` exceto `Flutter.Error`, `Flutter.Frame`, `Flutter.RebuiltWidgets` | `extensionKind` vira `message`; `extensionData` vira `details` |

Expansão de objeto: `getObject(isolateId, objectId)` → `Instance.fields` (nome e `valueAsString` ou referência). Objeto expirado (`Collected`/`Expired`, ou erro RPC) mostra "objeto não está mais disponível". Os streams `GC` e `Extension` são assinados uma vez no `VmServiceClient` compartilhado (SPEC-0002) e distribuídos aos contextos interessados.

## 8. Interface

Altera a SPEC-0003, seção 8:

- Coluna nova "isolate" (oculta quando só existe um).
- Filtros novos: isolates (múltipla escolha) e loggers (múltipla escolha, valores vistos na sessão). Origens ganham `gc` e `extension`, ambas desligadas por padrão.
- Painel de detalhes à direita ao selecionar uma entrada: árvore de campos, objetos expansíveis, botão "Copiar" (texto da mensagem e detalhes em JSON).
- Entrada de isolate encerrado mostra o nome do isolate esmaecido.

## 9. Requisitos não funcionais

- Os mesmos da SPEC-0003; eventos `GC` e `extension` contam no limite de 2 000 entradas por segundo.
- Expansão de objeto: timeout de 5 s.

## 10. Critérios de aceite

- **CA-01** — Dado um isolate secundário que executa `print('bg')`, então aparece uma entrada `stdout` com o `isolate` dele.
- **CA-02** — Dado um evento `GC` com `reason = 'scavenge'`, então aparece uma entrada `gc`, nível `fine`, mensagem começando com `GC (scavenge)`.
- **CA-03** — Dado `postEvent('my_app.login', {'user': 'a'})` no app, então aparece uma entrada `extension` com mensagem `my_app.login` e `details` `{user: a}`.
- **CA-04** — Dado um evento `Flutter.Frame`, então nenhuma entrada é criada.
- **CA-05** — Dado `log('x', error: StateError('boom'))`, quando o usuário expande `error` nos detalhes, então `getObject` é chamado e o campo `message` mostra `boom`.
- **CA-06** — Dado `getObject` retornando `Collected`, então o valor mostra "objeto não está mais disponível" e nenhuma exceção chega à interface.
- **CA-07** — Dado o filtro de isolates com só o principal, então entradas de outros isolates somem e voltam ao limpar o filtro.
- **CA-08** — Dado o filtro de loggers `{auth}`, então só entradas `logging` com `loggerName = auth` ficam visíveis.
- **CA-09** — Dado um isolate que termina, então suas entradas continuam no buffer.
- **CA-10** — Dado o estado inicial dos filtros, então as origens `gc` e `extension` estão desligadas.
