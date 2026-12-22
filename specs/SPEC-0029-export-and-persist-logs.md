# SPEC-0029 — Exportar logs e gravá-los em disco

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Console |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0003, SPEC-0011 |
| Altera | SPEC-0003 (seção 3), SPEC-0011 (seção 3) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

As [SPEC-0003](SPEC-0003-debug-console.md) e [SPEC-0011](SPEC-0011-structured-logging.md) deixam fora de escopo exportar e persistir o console. O console guarda no máximo 20 000 entradas em memória e as perde quando a sessão some. O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) tem "Exportar" no debug console, "Exportar .log" e o interruptor "Salvar em disco" na tela de logging.

## 2. Objetivo

O usuário exporta as entradas visíveis (com os filtros aplicados) para um arquivo `.log` de texto ou `.jsonl` estruturado. Ele também pode ligar "Salvar em disco" para a sessão ativa: a partir daí, toda entrada nova é anexada a um arquivo local, sem limite de 20 000, até ele desligar ou a sessão acabar.

## 3. Fora de escopo

- Reabrir no Flask um arquivo exportado.
- Rotação ou compressão de arquivos.
- Gravar entradas anteriores ao momento em que "Salvar em disco" foi ligado (para isso, exportar).
- Enviar logs para qualquer destino fora da máquina.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Gravação de log em disco | `LogFileSink` | Arquivo local, ligado pelo usuário para uma sessão, que recebe cada entrada nova do console. |

## 5. Modelo de domínio

Funções puras de formato:

- `format_log_line(entry)`: `HH:MM:SS.mmm NÍVEL [origem/logger] mensagem`, com o nível do glossário em maiúsculas (`WARNING`, `SEVERE`…) e `[origem]` quando não há logger, uma linha por entrada; quebras de linha da mensagem viram linhas seguintes com recuo de dois espaços; erro e stack trace, quando houver, vêm logo abaixo com o mesmo recuo.
- `format_jsonl(entry)`: um objeto JSON por linha com `time` (ISO 8601 com fuso), `level`, `source`, `logger?`, `isolate`, `message`, `error?`, `stackTrace?`.

**Entidade `LogFileSink`** (por sessão): `path`, `format`, `writtenCount`, `state` ∈ {`active`, `failed`, `closed`}.

- Invariantes: no máximo um sink por sessão; ao `SessionDisconnected` ou ao desligar, vai para `closed`; um erro de escrita leva a `failed` e nada mais é escrito.
- Eventos: `LogFileStarted(sessionId, path)`, `LogFileFailed(sessionId, reason)`, `LogFileClosed(sessionId, writtenCount)`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Exportar | Usuário clica "Exportar" e escolhe arquivo e formato | Grava as entradas visíveis no formato escolhido |
| Ligar gravação | Usuário liga "Salvar em disco" e escolhe o arquivo | `LogFileStarted`; cada `LogEntryAppended` da sessão é anexado |
| Desligar | Usuário desliga, ou `SessionDisconnected` | `LogFileClosed` |

O formato é escolhido pela extensão do arquivo: `.jsonl` para estruturado, qualquer outra para texto.

## 7. Contratos externos

Só o sistema de arquivos local. A exportação grava num temporário e renomeia. A gravação contínua abre o arquivo em modo de anexar e descarrega (flush) pelo menos a cada 1 s.

## 8. Interface

- Barra do console: botão "Exportar" ao lado de "Limpar"; desabilitado sem entradas visíveis.
- Painel lateral do console, seção "Arquivo": interruptor "Salvar em disco" com o caminho e a contagem ("1.204 entradas gravadas") quando ligado; em falha, "Gravação parou: <motivo>".
- Mensagens de fim: "Log exportado em <caminho>" ou a falha.

## 9. Requisitos não funcionais

- Exportar 20 000 entradas em menos de 1 s, fora da thread de UI; o arquivo sai inteiro ou não sai.
- A gravação contínua sustenta as 2 000 entradas por segundo da SPEC-0003 sem atrasar a interface (fila com escrita em lote).
- Arquivos criados com permissão `0600`.

## 10. Critérios de aceite

- **CA-01** — Dada uma entrada `warning` do logger `http` às 14:01:08.114, então a linha de texto é `14:01:08.114 WARNING [logging/http] mensagem`; uma entrada de `stdout` sai como `… INFO [stdout] mensagem`.
- **CA-02** — Dada uma mensagem de duas linhas com stack trace, então as linhas seguintes têm recuo de dois espaços.
- **CA-03** — Dada uma entrada, então a linha JSONL tem `time`, `level`, `source`, `isolate` e `message`, e `logger` só quando há.
- **CA-04** — Dados filtros ativos, quando o usuário exporta, então só as entradas visíveis vão para o arquivo.
- **CA-05** — Dado "Salvar em disco" ligado, quando chegam 25 000 entradas, então o arquivo tem 25 000 linhas, mesmo com o console limitado a 20 000.
- **CA-06** — Dado um erro de escrita, então o sink vai para `failed`, a interface mostra o motivo e o console continua recebendo entradas.
- **CA-07** — Dado `SessionDisconnected`, então o sink fecha e nenhuma escrita acontece depois.
- **CA-08** — Dada uma falha no meio da exportação, então nenhum arquivo parcial fica no destino.
- **CA-09** — Dado um arquivo criado pela exportação ou pela gravação, então a permissão é `0600`.
