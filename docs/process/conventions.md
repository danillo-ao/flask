# Convenções

## Idioma

| Onde | Idioma |
|---|---|
| Specs, ADRs, docs, commits, PRs | Português do Brasil |
| Identificadores, comentários de código, mensagens de log técnico | Inglês |
| Textos da interface do Flask | Português do Brasil (internacionalização fica para spec futura) |

O [glossário](../domain/ubiquitous-language.md) liga cada termo em português ao nome usado no código. Não invente sinônimos: se o glossário diz `DebugSession`, não existe `Session`, `DebugTarget` ou `Connection` com o mesmo significado.

## Branches

| Prefixo | Uso |
|---|---|
| `spec/NNNN-slug` | Escrever uma spec nova (só arquivos em `specs/` e `docs/`) |
| `feat/NNNN-slug` | Implementar uma spec aprovada |
| `fix/slug` | Corrigir código que diverge da spec |
| `chore/slug` | Build, CI, dependências, tooling |
| `docs/slug` | Documentação fora de specs/ADRs |

## Commits

[Conventional Commits](https://www.conventionalcommits.org/pt-br/) com o escopo igual ao bounded context e a spec entre colchetes quando houver:

```
feat(network): lista transações HTTP em tempo real [SPEC-0004]
fix(session): reconecta ao isolate principal após hot restart [SPEC-0002]
spec(memory): propõe comparação de perfis de alocação [SPEC-0009]
chore(ci): roda testes de integração no macOS
```

Escopos válidos: `bridge`, `session`, `console`, `network`, `cpu`, `memory`, `performance`, `shared`, `app` (composição/shell), `extension`, `ci`, `docs`.

## Pull requests

- Um PR de spec não contém código. Um PR de código não cria nem altera specs (pode mudar o `Status`).
- A descrição lista as specs e os critérios de aceite cobertos.
- O PR que torna o último CA de uma spec verde muda o status dela para `Implementada`.

## Código Dart (app)

- Análise estática estrita: `strict-casts`, `strict-inference`, `strict-raw-types` ligados. Zero warnings na `main`.
- Formatação com `dart format`. Sem exceções.
- Imutabilidade por padrão: value objects e eventos são `final class` com campos `final`, igualdade por valor.
- Erros esperados do domínio são valores (`sealed class` de resultado), não exceções. Exceções ficam para falhas de programação e são convertidas na fronteira da infraestrutura.
- Nenhum `print` no app. Use o logger do `shared_kernel`.
- As regras de importação entre camadas e contextos ([clean-architecture.md](../architecture/clean-architecture.md#regra-de-dependência)) são verificadas por lint no CI assim que o scaffold existir.

## Código TypeScript (extensão)

- `strict: true` no `tsconfig`.
- Camadas espelhando o app: `domain`, `application`, `infrastructure` (API do VS Code, WebSocket, sistema de arquivos).
- A API `vscode` só é importada em `infrastructure` e no `extension.ts` (composição).

## Testes

| Camada | Tipo | Dependências |
|---|---|---|
| domain | Unitário | Nenhuma |
| application | Unitário com fakes das portas | Fakes escritos à mão, sem framework de mock quando um fake simples resolve |
| infrastructure | Integração | `fixtures/sample_app` rodando em modo debug no macOS |
| presentation | Widget tests | Casos de uso falsos |
| extensão | Unitário + `@vscode/test-electron` | Servidor de bridge falso |

- O nome do teste começa com o id do critério de aceite: `test('SPEC-0004 CA-03: exibe status 500 em vermelho', ...)`.
- Teste que depende de tempo usa relógio injetado, nunca `sleep`.
- `fixtures/sample_app` tem telas que geram cada sinal que o Flask observa (requisições HTTP, alocação, frames lentos, logs, exceções). Novas specs que precisam de um sinal novo adicionam a tela ao fixture.
