# ADR-0008 — Ícones do Hugeicons

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-18 |

## Contexto

A interface do Flask precisa de ícones em navegação, botões e avisos. Ícones desenhados à mão no código (`Painter`) ficam inconsistentes entre si e custam manutenção. Um único conjunto garante traço, grade e peso visual homogêneos.

## Decisão

- **Todo ícone da interface vem do [Hugeicons](https://hugeicons.com)**, pacote gratuito `@hugeicons/core-free-icons` (licença MIT). Nenhum ícone desenhado à mão e nenhum outro conjunto (emoji e caracteres Unicode como ícone incluídos).
- Os ícones são **SVGs versionados** em `apps/flask/assets/icons/`, junto com `LICENSE-hugeicons.md`, e embutidos no binário (`include_image!`). O app não baixa nada em tempo de execução.
- Cada SVG sai do pacote com o traço fixo em branco (`#ffffff`) e é tingido na hora de desenhar. As cores vêm dos tokens de `shared_kernel::theme`.
- O acesso é pelo enum `Icon` em `shared_kernel/theme.rs`. Ícone novo = SVG novo em `assets/icons/` + variante no enum.
- Renderização com `egui_extras` (recurso `svg`).

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Ícones desenhados com `Painter` | Inconsistentes e caros de manter |
| Fonte de ícones (TTF) | Menos nítida em escalas fracionárias e mistura ícone com texto |
| Outro conjunto (Lucide, Phosphor) | Decisão de produto: um conjunto só, o Hugeicons |

## Consequências

- Só o conjunto gratuito é usado; ícones exclusivos do plano pago ficam fora.
- Cada ícone novo exige conferir que o nome existe no pacote gratuito.
- `egui_extras` com SVG traz `resvg`/`usvg` como dependências.
