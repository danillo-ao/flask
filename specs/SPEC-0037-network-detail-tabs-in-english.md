# SPEC-0037 — Nomes das abas do detalhe da requisição em inglês

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Network |
| Criada em | 2026-12-23 |
| Depende de | SPEC-0004 |
| Altera | SPEC-0004 (seção 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A [SPEC-0004](SPEC-0004-network-inspector.md) dá às abas do painel de detalhes nomes em português: Geral, Cabeçalhos da requisição, Corpo da requisição, Cabeçalhos da resposta, Corpo da resposta e Fases. Quem inspeciona HTTP conhece essas partes pelos nomes em inglês, os mesmos do DevTools do navegador, do HAR e da própria especificação HTTP. Traduzidos, os nomes são mais longos que o necessário: com o painel à direita ([SPEC-0034](SPEC-0034-network-detail-placement.md)), as sete abas quebram em três linhas e empurram o conteúdo para baixo.

## 2. Objetivo

No painel de detalhes da transação, as abas têm nomes fixos em inglês, curtos e reconhecíveis por quem já usou outro inspetor de rede. Com nomes menores, as abas ocupam menos linhas no painel à direita.

## 3. Fora de escopo

- Traduzir o conteúdo das abas (rótulos da aba General, mensagens de corpo vazio, botões).
- Traduzir o resto da tela de Requisições ou do Flask, ou oferecer escolha de idioma.
- Mudar a ordem, a quantidade ou o conteúdo das abas.

## 4. Termos novos

Nenhum.

## 5. Modelo de domínio

Nenhuma mudança.

## 6. Casos de uso

Nenhum novo. Abrir os detalhes de uma transação continua como na SPEC-0004.

## 7. Contratos externos

Nenhum.

## 8. Interface

Altera o item "Painel de detalhe" da seção 8 da SPEC-0004. As abas passam a se chamar, na mesma ordem:

| Antes | Agora |
|---|---|
| Geral | General |
| Cabeçalhos da requisição | Request Headers |
| Corpo da requisição | Request Body |
| Cabeçalhos da resposta | Response Headers |
| Corpo da resposta | Response Body |
| Fases | Timing |
| cURL ([SPEC-0027](SPEC-0027-network-har-and-curl.md)) | cURL |

Os nomes são os mesmos nas duas posições do painel (SPEC-0034). O resto do painel, inclusive as dicas "Detalhes embaixo", "Detalhes à direita" e "Fechar", continua em português.

## 9. Requisitos não funcionais

Nenhum novo.

## 10. Critérios de aceite

- **CA-01** — Dada uma transação selecionada, então as abas do painel de detalhes são, nesta ordem: General, Request Headers, Request Body, Response Headers, Response Body, Timing, cURL.
