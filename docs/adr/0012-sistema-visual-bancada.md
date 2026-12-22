# ADR-0012 — Sistema visual "Bancada"

| Campo | Valor |
|---|---|
| Status | Proposta |
| Data | 2026-12-22 |
| Substitui | [ADR-0010](0010-artefato-de-referencia-do-front-end.md) (ao ser aceita) |
| Complementa | [ADR-0008](0008-icones-hugeicons.md), [ADR-0009](0009-skills-de-design-para-front-end.md), [ADR-0011](0011-graficos-ao-vivo-movimento-continuo-e-fade-lateral.md) |

## Contexto

O ADR-0010 manda todo front-end partir do artefato de referência. O app foi redesenhado por inteiro, com as skills do ADR-0009, sob duas condições: toda informação mostrada hoje continua visível, e os gráficos ao vivo seguem o ADR-0011 sem mudança. O novo desenho não reproduz mais o artefato, então o ADR-0010 deixa de descrever o que está no código.

## Decisão

A referência visual do front-end passa a ser o sistema "Bancada", definido em `shared_kernel/theme.rs`. O artefato do ADR-0010 deixa de ser obrigatório.

### Princípios

- **Três degraus de grafite.** `WELL` (rebaixado: navegação, barra de status, blocos lidos do app), `BG` (área de trabalho) e `SURFACE` (painéis e barras de ferramentas). Painéis não têm sombra; a borda é uma linha fina (`BORDER`).
- **Painel cortado, não cartões soltos.** Leituras lado a lado ficam num painel só, dividido por linhas finas (`theme::seamed`): resumo de Performance, Bridge, tela de lançamento e tela sem VS Code. Nunca cartão dentro de cartão.
- **Âmbar é a pessoa; azul é o instrumento.** `ACCENT` (âmbar) marca a ação principal, o item atual da navegação, o foco do teclado e o desvio. Azul (`BLUE`, `CHART_BLUE`) marca o que foi lido do app: seleção, filtros ligados, séries de gráfico. Seleção usa `SELECTED`, nunca âmbar.
- **Leituras em mono, grandes.** Números lidos do app usam SF Mono (`theme::mono`) e, quando são a leitura principal de um painel, SF Mono Medium em 22 pt (`theme::reading`). A interface usa Inter.
- **Estados explícitos.** Todo controle tem repouso, hover, pressionado, foco visível e desabilitado. O foco é sempre `FOCUS` (âmbar).

### Tokens

| Token | Valor | Uso |
|---|---|---|
| `WELL` | `#0a0d10` | Navegação, barra de status, blocos rebaixados |
| `BG` | `#101317` | Área de trabalho |
| `SURFACE` | `#181c20` | Painéis, barras de ferramentas |
| `RAISED` / `HOVER` | `#21262a` / `#292e34` | Controles e hover |
| `BORDER` / `BORDER_STRONG` | `#2f3338` / `#4b5057` | Linhas finas, contorno de controles |
| `HEADING` / `TEXT` / `TEXT_SOFT` / `MUTED` | `#f3f5f8` / `#dee2e5` / `#c3c8cc` / `#a0a5ab` | Texto, do mais forte ao mais fraco |
| `ACCENT` / `ACCENT_INK` | `#f7b83d` / `#201301` | Ação principal e texto sobre ela |
| `BLUE` / `SELECTED` | `#71bfff` / `#193348` | Leituras, seleção |
| `CHART_BLUE` / `CHART_RASTER` | `#53a3f2` / `#a3dce7` | Séries de gráfico |
| `GREEN`, `RED`, `WARN` | `#64cf80`, `#f66d67`, `#f5ae39` | Estados (com fundos `GREEN_BG`, `ERR_BG`, `WARN_BG`) |

Contraste medido: `MUTED` tem ao menos 5,3:1 sobre os três degraus; `ACCENT_INK` sobre `ACCENT`, 10,3:1; o contorno de controles (`CONTROL_STROKE`) tem 3,8:1 sobre `BG`.

Medidas: barra superior 48, barra de status 26, navegação 224, controles e linhas de tabela 28. Raios: painel 6, controle 4, chip 3. Espaçamento em 4/8/12/16/24/32.

### Movimento

- Só mudanças de estado animam, com saída rápida (`EASE_OUT`): a tinta da aba desliza (`DUR_SHORT`, 0,16 s), o switch troca de lado (0,16 s), o hover da navegação aparece em 0,12 s (`DUR_MICRO`). Pressionar um botão o encolhe meio ponto, sem animação.
- Não animam: troca de tela, painéis de detalhe, listas, ações de teclado e cópia. São ações frequentes, e animação as deixaria lentas.
- Gráficos ao vivo continuam exatamente como no ADR-0011.

### Regras que continuam

- Cores que as specs exigem ficam: cartão amarelo para janela sem resposta ([SPEC-0023](../../specs/SPEC-0023-bridge-health-screen.md)), chips Warning e Severe nas cores de aviso e erro ([SPEC-0030](../../specs/SPEC-0030-console-level-counts-and-grouping.md)), valores acima do orçamento em vermelho ([SPEC-0031](../../specs/SPEC-0031-slowest-frames.md)), cor estável por biblioteca no flame chart ([SPEC-0005](../../specs/SPEC-0005-cpu-profiler.md)).
- Textos testados pelas specs não mudam, inclusive os que juntam partes com ponto médio ([SPEC-0026](../../specs/SPEC-0026-session-device-and-versions.md)).
- Ícones seguem o ADR-0008. As skills do ADR-0009 seguem obrigatórias; a precedência passa a ser: acessibilidade, depois este sistema, depois as skills.
- Tela nova usa os componentes de `theme.rs` (`panel`, `seamed`, `well`, `tool_bar`, `tabs`, `nav_item`, `switch`, `empty_state_with`, `primary_button`). Valor visual que se repete vira token ali, nunca literal na tela.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Manter o artefato do ADR-0010 e só ajustar cores | O pedido era um desenho novo; o artefato continuaria descrevendo outra interface |
| Publicar um artefato novo como referência | Duplica `theme.rs` e sai de sincronia; pode ser feito depois como vitrine, sem valor normativo |
| SF Pro como fonte da interface | O `ab_glyph` carrega só a instância padrão da fonte variável, que no SF Pro é a ótica Display (28 pt): fica larga demais em 12 a 13 pt |
| Baixar Host Grotesk ou Atkinson Hyperlegible Mono | Exige nova dependência de asset e licença; Inter e SF Mono já resolvem |

## Consequências

- Ao aceitar este ADR, o ADR-0010 passa para `Substituída por ADR-0012`, e o `CLAUDE.md` (seção 5) passa a apontar para `theme.rs` e este ADR em vez do artefato.
- SF Mono é lido de `/System/Applications/Utilities/Terminal.app` em tempo de execução. Sem ele, o app cai para Menlo e, depois, para a mono embutida do egui.
- A ordem da navegação foi agrupada por tarefa (logs, perfil, árvore, build, VS Code); nenhuma tela saiu ou mudou de nome.
