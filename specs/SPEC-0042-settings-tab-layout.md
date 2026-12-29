# SPEC-0042 — Aba Configurações em painéis por seção

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Settings |
| Criada em | 2026-12-29 |
| Depende de | SPEC-0041 |
| Altera | SPEC-0041 (seção 8, item "Tela", e os rótulos do CA-11) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A [SPEC-0041](SPEC-0041-settings-tab.md) criou a aba Configurações com um painel só, dividido em "Atualizações" e "Interface", e todas as escolhas em botões de opção abaixo do nome. O resultado é uma coluna de opções soltas à esquerda, com a metade direita vazia. As escolhas de duas opções não dizem o que mudam, e "Detalhes da requisição", que só afeta a tela de Requisições, fica junto do menu lateral.

O usuário forneceu uma imagem de referência para a tela, com um painel por seção e o controle à direita de cada configuração. Esta spec adota esse desenho para as configurações que já existem.

## 2. Objetivo

Cada seção da aba tem o título acima do seu próprio painel. Nas escolhas curtas, o nome e uma descrição ficam à esquerda e um controle segmentado fica à direita, então o usuário lê o valor vigente de cada uma percorrendo a borda direita. A política de atualização continua em lista, porque cada opção precisa da sua explicação. Nenhuma configuração, valor ou gravação muda.

## 3. Fora de escopo

- Configurações novas. A imagem mostra outras três, que ficam de fora:
  - "Porta" do Metro, que não existe no Flutter;
  - "Agrupar por base URL", que a [SPEC-0036](SPEC-0036-network-group-by-base-url.md) decidiu não gravar entre aberturas;
  - "Período de amostragem" inicial da CPU, que hoje se escolhe na tela de CPU ([SPEC-0005](SPEC-0005-cpu-profiler.md)).
- Mudar os textos da política de atualização, da falha ao gravar e da atualização indisponível.
- Usar o controle segmentado em outras telas.
- Mudar a aba Sobre.

## 4. Termos novos

Nenhum.

## 5. Modelo de domínio

Nenhuma mudança. As configurações, os donos, os valores e os padrões são os da seção 5 da SPEC-0041.

## 6. Casos de uso

Nenhum novo. "Mudar uma configuração" continua como na SPEC-0041.

## 7. Contratos externos

Nenhum. O `preferences.json` não muda.

## 8. Interface

Substitui a tabela de textos do item "Tela" da SPEC-0041. A tela continua no sistema "Bancada" ([ADR-0012](../docs/adr/0012-sistema-visual-bancada.md)), na mesma coluna centralizada e com rolagem.

**Seções**, nesta ordem, cada uma com o título fora e acima do seu painel:

| Seção | Configuração | Descrição | Controle |
|---|---|---|---|
| Interface | "Menu lateral" | "Recolhido mostra só os ícones." | Segmentado: "Expandido", "Recolhido" |
| Requisições | "Detalhes da requisição" | "Onde o painel de detalhes aparece na tela de Requisições." | Segmentado: "Embaixo", "À direita" |
| Atualizações | — | — | Lista com as três opções e descrições da SPEC-0041 |

- **Linha de configuração:** nome e descrição à esquerda, controle alinhado à borda direita do painel. A descrição quebra em mais de uma linha antes de encostar no controle.
- **Controle segmentado:** as opções ficam lado a lado numa moldura rebaixada. A vigente tem o fundo de seleção (`SELECTED`) e um contorno que as outras não têm.
- **Atualizações:** a lista ocupa a largura do painel, e o título da seção toma o lugar da linha "Quando houver uma versão nova", que sai.
- **Acessibilidade:** como na SPEC-0041, cada opção entra na ordem de Tab, é acionada por Enter ou Espaço, tem foco visível e expõe nome e estado de opção exclusiva ao leitor de tela.

**Estados:**

- **Falha ao gravar:** a mensagem da SPEC-0041 aparece no painel da configuração mudada, abaixo da descrição, ou abaixo da lista em "Atualizações".
- **Atualização indisponível:** a linha da SPEC-0041 aparece no painel "Atualizações", abaixo da lista.
- Continua sem estado vazio nem de carregamento.

## 9. Requisitos não funcionais

- Os da seção 9 da SPEC-0041.
- Na largura mínima da janela do Flask, com o menu lateral expandido, nenhum texto ou controle é cortado e não há rolagem horizontal.

## 10. Critérios de aceite

- **CA-01** — Dada a aba aberta, então os títulos aparecem de cima para baixo na ordem "Interface", "Requisições", "Atualizações", e "Quando houver uma versão nova" não aparece.
- **CA-02** — Dadas as linhas "Menu lateral" e "Detalhes da requisição", então cada uma mostra a sua descrição, o controle começa à direita do fim do nome e da descrição, e os dois controles terminam na mesma posição horizontal.
- **CA-03** — Dada a posição `Bottom`, quando o usuário escolhe "À direita" na aba, então a posição é `Right`; quando ele escolhe "Detalhes embaixo" na tela de Requisições, então a aba mostra "Embaixo" como vigente.
- **CA-04** — Dado o controle segmentado, quando o usuário chega a uma opção por Tab e aperta Enter ou Espaço, então ela é escolhida; e o leitor de tela recebe cada opção como opção exclusiva, com nome, e só a vigente marcada.
- **CA-05** — Dada uma falha ao gravar o modo do menu lateral, então a mensagem aparece abaixo da descrição de "Menu lateral" e acima do título "Requisições"; dada a atualização indisponível, então a linha aparece abaixo da última opção de "Atualizações".
- **CA-06** — Dada a janela na largura mínima com o menu lateral expandido, então todos os textos e controles da aba ficam dentro da largura da área de conteúdo.
