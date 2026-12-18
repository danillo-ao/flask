# ADR-0001 — Spec Driven Development com specs imutáveis

| Campo | Valor |
|---|---|
| Status | Proposta |
| Data | 2026-12-18 |
| Substitui | — |

## Contexto

O Flask integra três peças que evoluem em ritmos diferentes (app macOS, extensão do VS Code e o protocolo do VM Service, que é de terceiros). Comportamento implícito ou documentação que muda junto com o código dificultam saber o que foi decidido, quando e por quê. O projeto também será desenvolvido com ajuda de agentes de IA, que precisam de uma fonte da verdade estável.

## Decisão

- Todo comportamento observável nasce de uma spec em `specs/`, aprovada antes de qualquer código.
- Uma spec mesclada na `main` é imutável, exceto o campo Status.
- Mudança de comportamento é uma spec nova que declara `Altera:` ou `Substitui:` a anterior.
- Critérios de aceite são numerados e cada um tem teste automatizado que cita seu id.
- O processo completo está em [docs/process/spec-driven-development.md](../process/spec-driven-development.md).

## Alternativas consideradas

- **Specs vivas, editadas junto com o código.** Menos arquivos, mas perde o histórico de decisões e quebra a referência estável dos testes.
- **Apenas ADRs + issues.** Issues não são versionadas com o código e não descrevem o comportamento completo.

## Consequências

- Mais arquivos em `specs/` ao longo do tempo; o índice `specs/README.md` é obrigatório para saber o comportamento vigente.
- Erros de redação em specs mescladas ficam registrados. A revisão do PR da spec precisa ser cuidadosa.
- Agentes e pessoas têm uma regra simples e verificável: o diff de um arquivo de spec existente só pode tocar a linha de Status.
