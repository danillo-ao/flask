# SPEC-0034 — Posição do painel de detalhes das requisições

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Network |
| Criada em | 2026-12-22 |
| Depende de | SPEC-0004 |
| Altera | SPEC-0004 (seção 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A [SPEC-0004](SPEC-0004-network-inspector.md) põe o painel de detalhes da transação embaixo da tabela de requisições. Em janelas baixas, tabela e painel disputam a altura: com o detalhe aberto, sobram poucas linhas visíveis. Em monitores largos, sobra largura ao lado da tabela. Quem usa o Flask quer escolher onde o detalhe aparece.

## 2. Objetivo

Na tela de Requisições, o usuário escolhe se os detalhes da transação selecionada aparecem embaixo da tabela, como hoje, ou à direita dela. A troca é imediata, mantém a transação e a aba abertas, e a escolha continua valendo nas próximas vezes que o Flask abrir.

## 3. Fora de escopo

- Posição de painéis de detalhe em outras telas (Console, Performance, Inspector).
- Abrir os detalhes numa janela separada.
- Guardar entre aberturas o tamanho arrastado do painel; ele vale enquanto o Flask está aberto.
- Uma tela geral de configurações do Flask.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Posição dos detalhes | `DetailPlacement` | Onde o painel de detalhes da transação aparece na tela de Requisições: embaixo da tabela (`Bottom`) ou à direita dela (`Right`). |

## 5. Modelo de domínio

Nenhuma mudança no domínio do Network. `DetailPlacement` é uma preferência de interface com dois valores, `Bottom` e `Right`.

Invariante: sem preferência gravada, ou com valor que o Flask não reconhece, vale `Bottom`.

Nenhum evento de domínio.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Escolher a posição dos detalhes | Usuário escolhe "Detalhes embaixo" ou "Detalhes à direita" | O painel muda de lugar no mesmo quadro e a escolha é gravada |
| Abrir o Flask | Inicialização | Lê a escolha gravada; sem ela, os detalhes ficam embaixo |

## 7. Contratos externos

Só o sistema de arquivos local:

- Arquivo `~/Library/Application Support/Flask/preferences.json`, um objeto JSON. A escolha fica em `{"network": {"detail_placement": "bottom" | "right"}}`.
- A gravação escreve num arquivo temporário e renomeia. Outros campos do arquivo são preservados.
- Arquivo ausente, ilegível, com JSON inválido ou com valor desconhecido vale `"bottom"`, sem mensagem.
- Nenhum dado do app inspecionado entra no arquivo.

## 8. Interface

Altera o item "Painel de detalhe" da seção 8 da SPEC-0004:

- **Controle:** no cabeçalho do painel de detalhes, ao lado de "Fechar", dois botões de ícone com dica: "Detalhes embaixo" e "Detalhes à direita". O da posição atual aparece marcado. Sem transação selecionada não há painel nem controle, e a escolha continua gravada.
- **Embaixo:** como na SPEC-0004, o painel fica abaixo da tabela e é redimensionável pela borda de cima. Por mais que o painel suba, a tabela continua com o cabeçalho e ao menos uma linha à vista, sem ficar por baixo do painel.
- **À direita:** o painel fica ao lado da tabela, na altura toda da área abaixo da barra de filtros, e é redimensionável pela borda esquerda. A tabela mantém todas as colunas; a coluna URL encurta para caber.
- **Abas:** as mesmas sete abas da SPEC-0004 e da [SPEC-0027](SPEC-0027-network-har-and-curl.md) nas duas posições. Quando não cabem na largura do painel, quebram em mais de uma linha, sem rolagem horizontal.
- **Troca:** mudar de posição mantém a transação selecionada, a aba aberta e os cabeçalhos sensíveis já revelados. A troca não anima.
- Estados vazio, pausado e sem suporte da tabela não mudam.

## 9. Requisitos não funcionais

- A troca de posição acontece no quadro seguinte ao clique.
- Falha ao gravar a preferência não muda a posição atual nem interrompe a tela; a escolha só não sobrevive ao fechar o Flask.
- Ler a preferência não atrasa a abertura do Flask: o arquivo tem poucos bytes e é lido uma vez.

## 10. Critérios de aceite

- **CA-01** — Dado nenhum `preferences.json`, quando o Flask abre, então a posição dos detalhes é `Bottom`.
- **CA-02** — Dado `preferences.json` com `{"network": {"detail_placement": "right"}}`, quando o Flask abre, então a posição é `Right`.
- **CA-03** — Dado `preferences.json` com JSON inválido ou com `"detail_placement": "left"`, quando o Flask abre, então a posição é `Bottom`.
- **CA-04** — Dado `preferences.json` com outros campos, quando o usuário escolhe "Detalhes à direita", então o arquivo passa a ter `"right"` em `network.detail_placement` e os outros campos continuam iguais.
- **CA-05** — Dada uma transação selecionada com a aba "Corpo da resposta" aberta, quando a posição muda, então a mesma transação e a mesma aba continuam abertas.
- **CA-06** — Dada a área da tela de Requisições com altura `h`, então a altura máxima do painel de detalhes embaixo deixa pelo menos o cabeçalho e uma linha da tabela visíveis.
- **CA-07** — Dada uma falha ao gravar `preferences.json`, quando o usuário troca a posição, então o painel muda de lugar mesmo assim.
