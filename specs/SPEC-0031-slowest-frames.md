# SPEC-0031 — Ranking dos frames mais lentos

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Performance |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0007, SPEC-0010 |
| Altera | SPEC-0007 (seção 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A tela de performance da [SPEC-0007](SPEC-0007-frame-performance.md) mostra o gráfico de barras e os detalhes de um frame clicado. Achar o pior frame de um minuto de interação exige percorrer o gráfico com o mouse. O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) tem a tabela "Frames mais lentos" com hora, tela, build, raster e total.

O nome da "tela" não existe nos dados do frame. O que existe, quando o rastreamento aprimorado de builds da [SPEC-0010](SPEC-0010-enhanced-tracing-and-rebuild-stats.md) está ligado, são os eventos de build por widget na timeline do frame. Esta spec usa o widget com o build mais caro do frame no lugar da "tela".

## 2. Objetivo

Abaixo do gráfico, uma tabela lista os 10 frames retidos com maior tempo total, do pior para o melhor, com horário, build, raster e total. Com o rastreamento de builds ligado, cada linha mostra também o widget de build mais caro do frame. Clicar numa linha seleciona o frame no gráfico e abre os detalhes, como o clique na barra.

## 3. Fora de escopo

- Nome de rota ou de tela do app.
- Sugestões de correção ("Dica" do artefato): continuam fora de escopo, como nas SPEC-0007 e 0010.
- Configurar quantos frames aparecem.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Frames mais lentos | `SlowestFrames` | Os 10 frames retidos de maior tempo total, do maior para o menor. |
| Build mais caro | `costliestBuild` | Evento de build de widget com maior duração própria na timeline de um frame. |

## 5. Modelo de domínio

**Agregado `FrameTimeline`** (SPEC-0007) ganha a consulta `slowest(n)`:

- Ordena por `elapsed` decrescente; empate, o frame mais recente primeiro.
- Considera só os frames retidos: um frame que sai da janela sai do ranking.
- "Limpar" e `SessionDisconnected` esvaziam o ranking junto com a janela.

**`costliestBuild(frameTrace)`**: entre os eventos de build de widget da timeline do frame (os da SPEC-0010), o de maior duração própria (duração menos a dos filhos). Sem eventos de build, ausente.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Atualizar ranking | `FrameRecorded` ou frame saindo da janela | Recalcula `slowest(10)` |
| Descobrir build mais caro | Frame entra no ranking com rastreamento de builds ligado | Busca a timeline do frame (mesma consulta dos detalhes da SPEC-0007) e guarda `costliestBuild` |
| Abrir frame | Usuário clica numa linha | Seleciona o frame no gráfico e mostra os detalhes |

A timeline de um frame do ranking é buscada uma vez e guardada enquanto ele estiver retido.

## 7. Contratos externos

Nenhum novo. A timeline do frame vem de `getVMTimeline` com a janela do frame, como na SPEC-0007.

## 8. Interface

Painel "Frames mais lentos" abaixo do gráfico: colunas Hora, Widget, Build, Raster, Total. Valores acima do orçamento de frame em vermelho. A coluna Widget mostra o build mais caro, "—" sem rastreamento de builds ou enquanto carrega.

Estados: sem frames ("Nenhum frame ainda. Interaja com o app."), pausado (ranking congelado junto com o gráfico).

## 9. Requisitos não funcionais

- Manter o ranking custa O(log n) por frame novo (heap) com a janela de 3 600 frames.
- No máximo uma busca de timeline por frame do ranking; nenhuma busca com o rastreamento desligado.

## 10. Critérios de aceite

- **CA-01** — Dados 15 frames retidos, então o ranking tem os 10 de maior total, em ordem decrescente.
- **CA-02** — Dados dois frames com o mesmo total, então o mais recente aparece primeiro.
- **CA-03** — Dado um frame do ranking que sai da janela de retenção, então ele sai do ranking.
- **CA-04** — Dados eventos de build `HomeScreen` (11 ms com filho de 3 ms) e `ProdutoCard` (7 ms sem filhos), então o build mais caro é `HomeScreen` (8 ms próprios).
- **CA-05** — Dado o rastreamento de builds desligado, então a coluna Widget mostra "—" e nenhuma timeline é buscada para o ranking.
- **CA-06** — Dado o clique numa linha, então o frame fica selecionado no gráfico e os detalhes dele aparecem.
- **CA-07** — Dado "Limpar", então o ranking fica vazio.
