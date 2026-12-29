# SPEC-NNNN — Título curto no imperativo ou como capacidade

| Campo | Valor |
|---|---|
| Status | Proposta |
| Contexto | Bridge \| Session \| Console \| Network \| CPU Profiler \| Memory \| Performance \| Inspector \| Accessibility \| App Size \| Deep Links \| DTD \| Shared Preferences \| Call Stack \| Overview \| Update \| Settings |
| Criada em | AAAA-MM-DD |
| Depende de | — |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Por que esta spec existe. Se altera ou substitui outra, o que mudou e por quê.

## 2. Objetivo

O resultado observável para o usuário, em 2 a 5 frases.

## 3. Fora de escopo

O que alguém poderia esperar desta spec e ela **não** cobre.

## 4. Termos novos

Termos que entram no [glossário](../docs/domain/ubiquitous-language.md) por causa desta spec. "Nenhum" se não houver.

| Termo | Nome no código | Definição |
|---|---|---|

## 5. Modelo de domínio

Agregados, entidades e value objects afetados, com suas **invariantes** e os **eventos de domínio** que emitem.

## 6. Casos de uso

Um por linha: nome, gatilho (usuário, evento, timer), efeito.

| Caso de uso | Gatilho | Efeito |
|---|---|---|

## 7. Contratos externos

Portas da aplicação e chamadas a sistemas externos (VM Service, bridge, VS Code) com nomes exatos de métodos e campos.

## 8. Interface

O que o usuário vê e pode fazer. Sem layout pixel a pixel; estados (vazio, carregando, erro, com dados) são obrigatórios.

## 9. Requisitos não funcionais

Latência, limites de memória, tamanho de buffer, comportamento sob falha.

## 10. Critérios de aceite

Cada critério é verificável por teste automatizado.

- **CA-01** — Dado …, quando …, então ….
- **CA-02** — Dado …, quando …, então ….
