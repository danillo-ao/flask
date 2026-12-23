# SPEC-0036 — Agrupar requisições por base URL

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

A tabela de requisições da [SPEC-0004](SPEC-0004-network-inspector.md) é uma lista única em ordem de início. Um app costuma falar com vários servidores ao mesmo tempo: a API própria, um CDN de imagens, analytics, autenticação. Para olhar só as chamadas de um deles, hoje o usuário digita o host no filtro de texto e perde a visão dos outros. O console já resolve um problema parecido com "Agrupar por logger" ([SPEC-0030](SPEC-0030-console-level-counts-and-grouping.md)).

## 2. Objetivo

Na tela de Requisições, o usuário liga "Agrupar por base URL" e a tabela passa a mostrar as transações visíveis divididas em grupos recolhíveis, um por base URL, cada um com quantas transações tem. Assim ele vê de relance com quais servidores o app fala e quanto fala com cada um, e recolhe o que não interessa sem perder nada.

## 3. Fora de escopo

- Agrupar por prefixo de caminho (`/v1`, `/api`) ou por qualquer outro campo (método, status, tipo).
- Gravar entre aberturas do Flask se o agrupamento está ligado ou quais grupos estão recolhidos; valem enquanto o Flask está aberto, como no console.
- Contagens de erro, tempo ou bytes por grupo.
- Exportar HAR ou copiar cURL de um grupo inteiro.
- Mudar filtros, chips, contagens, resumo ou o painel de detalhes.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Base URL | `base_url` | Esquema, host e porta da URL de uma transação, sem caminho, query, fragmento nem credenciais. A porta só aparece quando não é a padrão do esquema. Ex.: `https://api.exemplo.com`, `http://10.0.2.2:8080`. |

## 5. Modelo de domínio

**`HttpTransaction`** (SPEC-0004) ganha o derivado `base_url() -> Option<String>`: a base URL da `uri`, com host em minúsculas e sem a porta padrão (`https://api.exemplo.com:443/x` vira `https://api.exemplo.com`). `None` quando a `uri` não é uma URL com host.

**Função `group_by_base_url(transactions)`**: recebe as transações visíveis, na ordem da tabela, e devolve grupos `{ base_url, transactions }`.

- Invariantes: cada transação está em exatamente um grupo; a soma dos tamanhos dos grupos é igual ao número de transações recebidas; não existe grupo vazio.
- Dentro do grupo, as transações mantêm a ordem recebida.
- Grupos em ordem alfabética da base URL; as transações sem base URL formam o grupo "Sem base URL", sempre por último.
- A ordem alfabética é de propósito diferente da do console (SPEC-0030, grupo mais recente primeiro): as requisições chegam a cada segundo, e os grupos não podem trocar de lugar sob o cursor enquanto o usuário clica.

Nenhum evento de domínio. Agrupar não muda o agregado `NetworkCapture` nem o `NetworkFilter`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Agrupar | Usuário liga "Agrupar por base URL" | A tabela mostra as transações visíveis em grupos por base URL |
| Desagrupar | Usuário desliga o interruptor | A tabela volta à lista única da SPEC-0004 |
| Recolher ou expandir grupo | Usuário clica no cabeçalho de um grupo | Esconde ou mostra as transações daquele grupo |

## 7. Contratos externos

Nenhum. A base URL vem da `uri` já recebida de `ext.dart.io.getHttpProfile`.

## 8. Interface

Altera o item "Tabela" da seção 8 da SPEC-0004:

- **Interruptor:** "Agrupar por base URL" na barra de filtros, desligado ao abrir o Flask.
- **Cabeçalho de grupo:** uma linha na largura da tabela com a seta de recolher, a base URL e o número de transações visíveis do grupo. Clicar no cabeçalho recolhe ou expande.
- **Linhas:** com o agrupamento ligado, a coluna URL mostra só o caminho, sem o host, que já está no cabeçalho do grupo. As outras colunas não mudam.
- **Filtros:** os grupos são feitos depois dos filtros. Um grupo sem transação visível não aparece; o número do cabeçalho conta só as visíveis.
- **Recolhido:** o grupo continua recolhido quando chegam transações novas dele (o número do cabeçalho aumenta) e quando os filtros mudam. Recolher o grupo da transação selecionada não fecha o painel de detalhes.
- **Sem mudança:** chips e suas contagens, "N de M", linha de resumo, painel de detalhes, exportar HAR e os estados vazio, pausado e sem suporte continuam como nas SPEC-0004, 0027, 0028 e 0034.

## 9. Requisitos não funcionais

- Agrupar 2 000 transações visíveis em menos de 5 ms (mesmo limite do resumo da SPEC-0028).
- Com o agrupamento ligado, a tabela com 2 000 transações continua rolando a 60 fps (SPEC-0004): os cabeçalhos de grupo são linhas da mesma lista virtualizada.

## 10. Critérios de aceite

- **CA-01** — Dadas as URIs `https://api.exemplo.com/v1/pedidos?page=2`, `http://10.0.2.2:8080/health` e `https://API.exemplo.com:443/x`, então as bases URL são `https://api.exemplo.com`, `http://10.0.2.2:8080` e `https://api.exemplo.com`.
- **CA-02** — Dada uma transação cuja `uri` não é uma URL com host, então `base_url` é `None` e ela fica no grupo "Sem base URL".
- **CA-03** — Dadas transações visíveis de `https://cdn.exemplo.com`, de `https://api.exemplo.com` e uma sem base URL, quando o agrupamento é ligado, então há 3 grupos, nesta ordem: `https://api.exemplo.com`, `https://cdn.exemplo.com`, "Sem base URL".
- **CA-04** — Dadas três transações de `https://api.exemplo.com` intercaladas com outras, então dentro do grupo elas aparecem na mesma ordem relativa da tabela sem agrupamento.
- **CA-05** — Dado `onlyErrors` ligado e um grupo sem nenhuma transação com erro, então esse grupo não aparece e os cabeçalhos dos outros contam só as transações com erro.
- **CA-06** — Dado um grupo recolhido, então as transações dele não aparecem e as dos outros grupos sim; quando chega uma transação nova desse grupo, o número do cabeçalho aumenta em 1 e ela continua escondida.
- **CA-07** — Dado o agrupamento ligado, então a coluna URL de `https://api.exemplo.com/v1/pedidos` mostra `/v1/pedidos`; desligado, mostra host e caminho como antes.
