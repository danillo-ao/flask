# Spec Driven Development

No Flask, a spec é a fonte da verdade do comportamento. Código, testes e documentação derivam dela. Este documento define o ciclo de vida de uma spec e a regra de imutabilidade.

## 1. Regra de ouro: specs são imutáveis

Uma spec que chegou à branch `main` **não é mais editada**. A única exceção é o campo **Status** da tabela de metadados.

Por que:

- O histórico de decisões fica legível sem `git blame`: cada mudança de comportamento é um documento com data, motivo e escopo.
- Testes que citam `SPEC-0004 CA-03` continuam apontando para o mesmo texto para sempre.
- Revisões ficam pequenas: o PR de uma mudança mostra só a mudança, não um diff misturado num documento antigo.

### O que conta como alteração proibida

Qualquer mudança no corpo de uma spec já mesclada: texto, critérios de aceite, diagramas, tabelas, links, inclusive correção de digitação. Erros de digitação que não mudam o sentido ficam como estão. Erros que mudam o sentido viram uma spec nova.

### O que é permitido

| Arquivo | O que pode mudar |
|---|---|
| `specs/SPEC-NNNN-*.md` | Apenas o valor da linha `Status` |
| `specs/README.md` (índice) | Livre: é um índice derivado |
| `specs/_template.md` | Livre, via PR. Não afeta specs existentes |

Enquanto a spec está num PR aberto (ainda não mesclada), ela pode ser editada livremente pela revisão.

## 2. Ciclo de vida

```mermaid
stateDiagram-v2
    [*] --> Proposta: PR mesclado
    Proposta --> Aprovada: revisão aceita
    Proposta --> Rejeitada
    Aprovada --> EmImplementacao: primeiro PR de código
    EmImplementacao --> Implementada: todos os CA com teste passando
    Aprovada --> Substituida
    EmImplementacao --> Substituida
    Implementada --> Substituida
    Rejeitada --> [*]
    Substituida --> [*]
```

| Status | Quando |
|---|---|
| `Proposta` | Escrita e mesclada, aguardando decisão. Nenhum código pode ser escrito para ela. |
| `Aprovada` | Aceita. Pode ser implementada. |
| `Em implementação` | Existe pelo menos um PR de código mesclado que a implementa. |
| `Implementada` | Todos os critérios de aceite têm teste automatizado passando na `main`. |
| `Rejeitada` | Não será implementada. O texto fica como registro do porquê. |
| `Substituída por SPEC-NNNN` | Outra spec a tornou obsoleta por inteiro. |

Uma spec `Proposta` que precisa de ajustes antes de ser aprovada é `Rejeitada` e substituída por uma nova proposta. Para evitar isso, discuta e ajuste a spec **dentro do PR**, antes do merge.

## 3. Como mudar um comportamento

1. Crie uma spec nova a partir de [specs/_template.md](../../specs/_template.md), com o próximo número livre.
2. Preencha os metadados de relação:
   - `Altera: SPEC-0004 (seções 5 e 9)` quando a nova spec muda **parte** da anterior. A anterior continua válida no que não foi alterado.
   - `Substitui: SPEC-0004` quando a nova spec cobre **tudo** o que a anterior cobria. A anterior passa a `Substituída por SPEC-NNNN` no mesmo PR.
3. Na seção "Contexto e problema", explique o que mudou e por quê.
4. Atualize o índice em [specs/README.md](../../specs/README.md), incluindo a coluna "Alterada por" da spec antiga.

O comportamento vigente de uma funcionalidade é: a spec original + todas as specs que a alteram, na ordem numérica. O índice é o mapa para isso.

## 4. Quando **não** é preciso spec

- Correção de bug em que o código não faz o que a spec aprovada diz.
- Refatoração sem mudança de comportamento observável.
- Mudanças de build, CI, dependências e tooling que não alteram comportamento.
- Documentação fora de `specs/` e `docs/adr/`.

Se houver dúvida se algo muda comportamento, escreva a spec.

## 5. Numeração e nomes

- Formato do arquivo: `specs/SPEC-NNNN-slug-em-kebab-case.md`, número com 4 dígitos, sequencial, nunca reutilizado (nem de spec rejeitada).
- Uma spec cobre **um** comportamento coeso de **um** bounded context. Se precisa tocar dois contextos, divida ou declare a dependência com `Depende de:`.

## 6. Qualidade mínima de uma spec

Para passar de `Proposta` a `Aprovada`, a spec precisa:

- [ ] Declarar o bounded context.
- [ ] Definir o que está **fora de escopo**.
- [ ] Usar apenas termos do [glossário](../domain/ubiquitous-language.md), ou introduzir os novos na seção própria.
- [ ] Descrever o modelo de domínio afetado: agregados, invariantes e eventos.
- [ ] Ter critérios de aceite numerados (`CA-01`...) no formato Dado/Quando/Então, cada um verificável por teste automatizado.
- [ ] Não ter questões em aberto. Uma dúvida não resolvida impede a aprovação.

## 7. Rastreabilidade

| Artefato | Como referencia a spec |
|---|---|
| Branch | `spec/0004-network-inspector` |
| Commit | `feat(network): captura transações HTTP [SPEC-0004]` |
| PR | Descrição lista as specs e os CA cobertos |
| Teste | Nome começa com `SPEC-0004 CA-03:` |

## 8. ADRs seguem a mesma regra

Decisões de arquitetura em [docs/adr/](../adr/README.md) são imutáveis do mesmo jeito: só o status muda. Rever uma decisão é escrever uma ADR nova que substitui a anterior.
