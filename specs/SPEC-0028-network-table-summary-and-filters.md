# SPEC-0028 — Resumo, filtros de erro e lentidão, coluna de tipo e credenciais mascaradas na tela de requisições

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Network |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0004 |
| Altera | SPEC-0004 (seções 6 e 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A tela de requisições da [SPEC-0004](SPEC-0004-network-inspector.md) filtra por texto, método e faixa de status. O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) acrescenta: chips com contagem ("Todas 128", "Erros 3", "Lentas >1 s 4"), uma coluna "Tipo" com o `Content-Type` da resposta, um resumo "Tempo total 14,2 s · 1,6 MB transferidos" e o cabeçalho `Authorization` mascarado ("Bearer ••••••") nos detalhes.

## 2. Objetivo

O usuário vê de relance quantas requisições falharam ou demoraram, filtra só essas com um clique, sabe o tipo de cada resposta sem abrir os detalhes e lê o total de tempo e de bytes das requisições visíveis. Credenciais não ficam expostas na tela por padrão.

## 3. Fora de escopo

- Configurar o limite de "lenta" (fixo em 1 s, como a [SPEC-0022](SPEC-0022-session-overview.md)).
- Mascarar credenciais no HAR e no cURL da [SPEC-0027](SPEC-0027-network-har-and-curl.md): exportar é um pedido explícito e leva os valores reais.
- Mascarar valores dentro de corpos.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Requisição com erro | `isError` | Transação `failed` ou `completed` com `statusCode ≥ 400`. |
| Cabeçalho sensível | `isSensitiveHeader` | `Authorization`, `Proxy-Authorization`, `Cookie`, `Set-Cookie` ou `X-Api-Key`, sem diferenciar maiúsculas. |

"Requisição lenta" vem da SPEC-0022.

## 5. Modelo de domínio

**`NetworkFilter`** (SPEC-0004) ganha `onlyErrors: bool` e `onlySlow: bool`. Ligados juntos, valem os dois (E). Combinam com os filtros existentes.

**Value object `CaptureSummary`**: `total`, `errors`, `slow` sobre todas as transações gravadas; `elapsed` e `bytes` sobre as transações visíveis.

- `elapsed` = do menor `startTime` ao maior `endTime` das visíveis terminadas (não a soma das durações).
- `bytes` = soma do tamanho da resposta das visíveis; ausente conta 0.

**Função `mask_header(name, value)`**: para cabeçalho sensível, mantém o primeiro token quando ele é um esquema (`Bearer`, `Basic`, `Digest`) e troca o resto por `••••••`; para os demais, devolve o valor.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Filtrar erros | Usuário liga o chip "Erros" | `onlyErrors = true` |
| Filtrar lentas | Usuário liga o chip "Lentas >1 s" | `onlySlow = true` |
| Mostrar credencial | Usuário clica no ícone de olho de um cabeçalho mascarado | Mostra o valor real daquele cabeçalho até trocar de transação |

## 7. Contratos externos

Nenhum novo. O tipo vem do `content-type` de `responseHeaders` já recebido.

## 8. Interface

- Chips: "Todas N" (limpa `onlyErrors` e `onlySlow`), métodos (como hoje), "Erros N" e "Lentas >1 s N".
- Tabela: coluna "Tipo" entre "Status" e "Tamanho", com o `Content-Type` sem parâmetros (`application/json`); sem resposta, "—".
- Linha de resumo acima da tabela: "Tempo total X · Y transferidos".
- Detalhes: cabeçalhos sensíveis aparecem mascarados, com o ícone de olho para revelar.

## 9. Requisitos não funcionais

- Contagens atualizadas de forma incremental a cada `TransactionUpserted`, sem percorrer a gravação.
- Resumo sobre 2 000 transações visíveis calculado em menos de 5 ms.

## 10. Critérios de aceite

- **CA-01** — Dadas transações com status 200, 404, 500 e uma `failed`, então "Erros" conta 3.
- **CA-02** — Dado `onlyErrors`, então só as 3 aparecem; somado a um filtro de método `GET`, só as de erro com `GET`.
- **CA-03** — Dado `onlySlow`, então só aparecem transações com duração > 1 s.
- **CA-04** — Dadas duas visíveis de 0 a 2 s e de 1 a 5 s, então o tempo total é 5 s.
- **CA-05** — Dado `content-type: application/json; charset=utf-8`, então a coluna Tipo mostra `application/json`.
- **CA-06** — Dado `Authorization: Bearer abc.def`, então o detalhe mostra `Bearer ••••••`; dado `Cookie: a=1`, mostra `••••••`.
- **CA-07** — Dado o clique no olho, então o valor real aparece; ao trocar de transação, volta a ficar mascarado.
- **CA-08** — Dada uma transação com `Authorization`, então o cURL da SPEC-0027 contém o valor real.
