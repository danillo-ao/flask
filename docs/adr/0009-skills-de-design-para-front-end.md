# ADR-0009 — Skills de design obrigatórias no front-end

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-18 |

## Contexto

A interface é redesenhada com ajuda de agentes de IA. Sem um critério comum, cada rodada produz um visual diferente e o resultado perde homogeneidade. O artefato de referência define a paleta e o layout; faltava definir **como** o agente deve decidir detalhes de tipografia, espaço, movimento e acabamento.

## Decisão

Toda implementação ou alteração de front-end (qualquer código em `presentation`, em `shared_kernel/theme.rs` ou nos assets visuais) **deve invocar estas skills** antes de escrever o código:

| Skill | Papel |
|---|---|
| `hallmark` | Direção visual e portão de qualidade contra defaults genéricos |
| `ui-ux-pro-max:ui-ux-pro-max` | Inteligência de UX: hierarquia, estados, acessibilidade, padrões |
| `design-taste-frontend` (taste) | Gosto e consistência de sistema, sem aparência "gerada" |
| `impeccable` | Fundamentos: tokens semânticos, estados explícitos, WCAG 2.2 AA |
| `emil-design-eng` (Emil Kowalski) | Acabamento e movimento: durações curtas, easing, feedback de toque |

Regras de aplicação:

- As skills orientam as **decisões**; a paleta, o layout e os componentes continuam vindo do artefato de referência e de `shared_kernel/theme.rs`. Quando uma skill pressupõe web (CSS, HTML) e o app é `egui`, vale o princípio (tokens, estados, movimento curto), não a sintaxe.
- Conflito entre uma skill e o artefato de referência: o artefato vence; acessibilidade vence os dois.
- Ícones seguem o [ADR-0008](0008-icones-hugeicons.md).

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Deixar cada agente decidir sozinho | Visual diferente a cada rodada |
| Escrever um guia de estilo próprio e longo | Duplica o que as skills já cobrem; o `theme.rs` já guarda os tokens |

## Consequências

- Mudanças de front-end ficam um pouco mais lentas por carregar as skills.
- Se uma skill sair de uso, esta ADR é substituída por uma nova com a lista atualizada.
