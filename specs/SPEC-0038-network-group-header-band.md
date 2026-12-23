# SPEC-0038 — Cabeçalho de grupo destacado na tabela de requisições

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Network |
| Criada em | 2026-12-23 |
| Depende de | SPEC-0036 |
| Altera | SPEC-0036 (seção 8, item "Cabeçalho de grupo") |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Com "Agrupar por base URL" ligado ([SPEC-0036](SPEC-0036-network-group-by-base-url.md)), o cabeçalho de cada grupo é uma linha com a mesma fonte, a mesma cor e o mesmo fundo das linhas de transação. A única diferença é a seta de recolher na coluna Método e um traço fino acima dela. De relance, `https://api.exemplo.com` (cabeçalho) e `/categories` (transação) parecem a mesma coisa.

O cabeçalho também fica preso na largura da coluna URL: uma base URL longa é cortada (`https://api.finance…`) e o número de transações, que vem depois dela, some, embora a SPEC-0036 peça que ele apareça. As colunas à direita ficam vazias nessa linha.

O console já tem um cabeçalho de grupo que se distingue das linhas: o "Agrupar por logger" da [SPEC-0030](SPEC-0030-console-level-counts-and-grouping.md) pinta o cabeçalho com uma faixa de fundo.

## 2. Objetivo

Com o agrupamento ligado, o usuário diferencia na hora um cabeçalho de grupo de uma transação: o cabeçalho é uma faixa de fundo na largura inteira da tabela, desenhada como o cabeçalho de grupo do console, e a base URL vem marcada com um ícone de servidores. A base URL e o número de transações ocupam a faixa inteira, então a base URL aparece completa sempre que a tabela tiver largura para isso, e o número nunca some.

## 3. Fora de escopo

- Mudar o cabeçalho de grupo do console.
- Recuar, colorir ou marcar as linhas de transação dentro de um grupo.
- Ícone, favicon ou cor diferentes para cada base URL.
- Mudar a ordem dos grupos, o recolhimento ou o que o número conta (continua como na SPEC-0036).

## 4. Termos novos

Nenhum.

## 5. Modelo de domínio

Nenhuma mudança.

## 6. Casos de uso

Nenhum novo. Recolher ou expandir um grupo continua como na SPEC-0036.

## 7. Contratos externos

Nenhum.

## 8. Interface

Altera o item "Cabeçalho de grupo" da seção 8 da SPEC-0036:

- **Faixa:** o cabeçalho de grupo tem fundo na cor de superfície do tema, a mesma do cabeçalho de grupo do console, de uma borda à outra da tabela, sem quebras entre as colunas. As linhas de transação continuam sem fundo, exceto o da seleção e o do mouse por cima.
- **Conteúdo:** a seta de recolher fica na coluna Método. O ícone de servidores (`server-stack-03` do Hugeicons, traço arredondado, [ADR-0008](../docs/adr/0008-icones-hugeicons.md), o mesmo em grupo recolhido ou expandido: a seta já diz o estado) começa no alinhamento da coluna URL, e a base URL vem logo depois dele e segue até o fim da tabela, passando por cima das colunas vazias desta linha. O número de transações vem logo depois dela, em texto menor e apagado, como no console. "Sem base URL" mantém o texto da SPEC-0036.
- **Base URL longa:** só é cortada, com "…" no fim, quando não cabe entre a coluna URL e a borda direita da tabela. O número de transações aparece sempre inteiro.
- **Mouse:** passar o mouse sobre o cabeçalho mostra a mãozinha e não muda o fundo, como no console. Clicar recolhe ou expande, como antes.
- **Sem mudança:** o traço acima do cabeçalho, a tabela sem agrupamento, as linhas de transação, chips, filtros, resumo, detalhe e exportação.

## 9. Requisitos não funcionais

- O cabeçalho continua sendo uma linha da mesma lista virtualizada (SPEC-0036, seção 9): a tabela com 2 000 transações agrupadas continua rolando a 60 fps.

## 10. Critérios de aceite

- **CA-01** — Dado o agrupamento ligado, quando o cabeçalho de um grupo é desenhado numa tabela de qualquer largura, então ele pinta um retângulo na cor de superfície que vai da borda esquerda à borda direita da tabela, na altura da linha.
- **CA-02** — Dada a base URL `https://fpxihazvajjedyjtxhe.supabase.co` com 3 transações, numa tabela de 720 pt (em que a coluna URL tem menos largura que a base URL), então o cabeçalho mostra a base URL inteira, sem "…", seguida de `3`.
- **CA-03** — Dada a mesma base URL numa tabela de 240 pt, então a base URL termina em "…" e `3` aparece inteiro, depois dela e dentro da tabela.
- **CA-04** — Dado o agrupamento ligado, então o cabeçalho de grupo, recolhido ou expandido, mostra o ícone de servidores entre a seta e a base URL, a partir do alinhamento da coluna URL.
