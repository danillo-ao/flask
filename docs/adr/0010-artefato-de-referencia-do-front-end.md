# ADR-0010 — Artefato de referência obrigatório no front-end

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-18 |
| Complementa | [ADR-0009](0009-skills-de-design-para-front-end.md) |

## Contexto

O ADR-0009 cita "o artefato de referência" como fonte de paleta, layout e componentes, mas não diz qual é. Sem o link no repositório, cada agente escolhe uma base diferente.

## Decisão

Todo desenvolvimento de front-end (código em `presentation`, em `shared_kernel/theme.rs` ou nos assets visuais) **parte do artefato de referência**:

<https://claude.ai/artifact/GhxefXVXHDMeTLC3wRMCJS#page-dcb81aee8d83>

Regras de aplicação:

- Antes de criar ou alterar uma tela, o agente consulta a página do artefato e reproduz seu layout, paleta, tipografia e componentes. Valores que se repetem entram em `shared_kernel/theme.rs`.
- O artefato é um canvas web e o app é `egui`: vale a aparência e a estrutura, não a sintaxe (HTML/CSS).
- Uma tela que o artefato ainda não cobre segue o mesmo sistema visual; quem a cria registra a divergência na descrição do PR, para o artefato ser atualizado.
- Precedência (herdada do ADR-0009): acessibilidade vence o artefato, que vence as skills de design. Ícones seguem o [ADR-0008](0008-icones-hugeicons.md).

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Copiar paleta e layout para um documento no repositório | Duplica o artefato e sai de sincronia |
| Deixar só o `theme.rs` como referência | Ele guarda os tokens, não o layout das telas |

## Consequências

- O link passa a ser parte do contrato do front-end; se o artefato mudar de endereço, uma ADR nova substitui esta.
- O artefato precisa estar acessível a quem desenvolve.
