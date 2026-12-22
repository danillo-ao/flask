# SPEC-0030 — Contagem por nível e por logger, e agrupamento por logger no console

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Console |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0003, SPEC-0011 |
| Altera | SPEC-0003 (seção 8), SPEC-0011 (seção 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O console da [SPEC-0003](SPEC-0003-debug-console.md) filtra por nível mínimo numa lista suspensa, e a [SPEC-0011](SPEC-0011-structured-logging.md) acrescenta caixas de seleção de loggers sem contagem. O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) mostra chips de nível com a contagem de cada um ("Info 812", "Warn 41", "Erro 9"), a contagem por tag (logger) na lateral ("http 412") e a opção "Agrupar por tag". Sem contagens, o usuário não sabe se há erros sem rolar a lista.

## 2. Objetivo

A barra do console mostra um chip por faixa de nível com quantas entradas a sessão tem naquela faixa; clicar num chip define o nível mínimo. A lista de loggers mostra a contagem de cada um. Com "Agrupar por logger" ligado, a lista visível passa a ser dividida em grupos recolhíveis por logger.

## 3. Fora de escopo

- Mudar a semântica do filtro de nível (continua sendo nível mínimo, SPEC-0003).
- Gráfico de volume de logs no tempo.
- Agrupar por outro campo (origem, isolate).
- Janela de tempo ("Últimos 5 min" do artefato).

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Faixa de nível | `LevelBand` | Agrupamento dos níveis para a interface: `fine` (finest, finer, fine), `config`, `info`, `warning`, `severe` (severe, shout). |

## 5. Modelo de domínio

**Agregado `ConsoleLog`** (SPEC-0003) ganha contadores:

- `countsByBand: Map<LevelBand, u32>` e `countsByLogger: Map<String, u32>` sobre as entradas retidas.
- Invariantes: a soma de `countsByBand` é igual ao número de entradas retidas; quando uma entrada sai pelo limite de 20 000, os contadores dela diminuem; `Cleared` zera tudo.

**Função `group_by_logger(entries)`**: grupos com chave = logger, ou `[origem]` para entradas sem logger. Dentro do grupo, ordem cronológica; grupos ordenados pela entrada mais recente de cada um, o mais recente primeiro.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Contar | `LogEntryAppended`, descarte pelo limite, `Cleared` | Atualiza os contadores |
| Escolher faixa | Usuário clica num chip | Nível mínimo = menor nível da faixa; "Tudo" = `finest` |
| Agrupar | Usuário liga "Agrupar por logger" | A lista visível é mostrada em grupos; recolher um grupo esconde as entradas dele |

## 7. Contratos externos

Nenhum.

## 8. Interface

- Barra: chips "Tudo N", "Fine N", "Config N", "Info N", "Warning N", "Severe N"; o chip do nível mínimo atual fica marcado. Warning e Severe usam as cores de aviso e erro do tema. Substituem a lista suspensa "Nível".
- Lateral, seção "Loggers": cada caixa com o nome e a contagem à direita.
- Interruptor "Agrupar por logger" na barra; cabeçalho de grupo com nome, contagem visível e seta de recolher.
- Barra de status do console: "N entradas · M erros" (erros = faixa `severe`).

## 9. Requisitos não funcionais

- Contadores atualizados em O(1) por entrada; nada é recontado ao filtrar.
- Agrupar 20 000 entradas em menos de 100 ms (mesmo limite do filtro da SPEC-0003).

## 10. Critérios de aceite

- **CA-01** — Dadas entradas `finest`, `fine`, `info`, `shout` e `severe`, então as faixas contam fine 2, info 1, severe 2.
- **CA-02** — Dado o console no limite de 20 000, quando chega uma entrada nova, então a contagem da faixa da entrada descartada diminui em 1.
- **CA-03** — Dado `Cleared`, então todos os contadores são 0.
- **CA-04** — Dado o clique no chip "Warning", então o nível mínimo é `warning`; no chip "Fine", é `finest`.
- **CA-05** — Dadas 3 entradas do logger `http`, então a lista de loggers mostra `http 3`.
- **CA-06** — Dadas entradas de `http`, `auth` e uma de `stdout`, com agrupamento ligado, então há 3 grupos (`http`, `auth`, `[stdout]`) ordenados pela entrada mais recente de cada um.
- **CA-07** — Dado um grupo recolhido, então as entradas dele não aparecem e as dos outros grupos continuam.
