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

## Código Rust (app)

- `cargo clippy --all-targets -- -D warnings` sem avisos e `cargo fmt` sem diferenças (`rustfmt.toml` do app). Zero warnings na `main`.
- `unsafe` proibido (`unsafe_code = "forbid"`).
- Imutabilidade por padrão: value objects e eventos são `struct`/`enum` com `Clone`, `Debug` e `PartialEq`; estado mutável só dentro de agregados e serviços de aplicação, atrás de `Mutex` que nunca atravessa um `.await`.
- Erros esperados do domínio são valores (`Result`, `Option`, `enum` de resultado). `panic!`/`expect` ficam para invariantes de programação (ex.: mutex envenenado).
- Nada de `println!` no app; a única saída é a falha de inicialização em `bootstrap::run`.
- As regras de importação entre camadas e contextos ([clean-architecture.md](../architecture/clean-architecture.md#regra-de-dependência)) são verificadas na revisão; um lint de CI fica para spec futura.

## Código TypeScript (extensão)

- `strict: true` no `tsconfig`.
- Camadas espelhando o app: `domain`, `application`, `infrastructure` (API do VS Code, WebSocket, sistema de arquivos).
- A API `vscode` só é importada em `infrastructure` e no `extension.ts` (composição).

## Testes

| Camada | Tipo | Dependências |
|---|---|---|
| domain | Unitário (`#[cfg(test)]` no próprio arquivo) | Nenhuma |
| application | Integração em `tests/` | VM Service falso em processo (`tests/support`); portas com fakes escritos à mão, sem framework de mock |
| infrastructure | Integração em `tests/` | VM Service falso e cliente WebSocket real na bridge. Conferência contra `fixtures/sample_app` em debug no macOS é manual, antes de cada release |
| presentation | Unitário das funções puras de formatação e rótulos | Nenhuma (`egui` não tem widget tests; a UI é conferida a olho) |
| extensão | Unitário + `@vscode/test-electron` | Servidor de bridge falso |

- O nome do teste começa com o id do critério de aceite: `fn spec_0004_ca_03_exibe_status_500_em_vermelho()`.
- Teste que depende de tempo usa intervalos curtos injetados (`poll_interval`, `handshake_timeout`) e espera por condição (`wait_until`), nunca `sleep` fixo para sincronizar.
- `fixtures/sample_app` tem telas que geram cada sinal que o Flask observa (requisições HTTP, alocação, frames lentos, logs, exceções). Novas specs que precisam de um sinal novo adicionam a tela ao fixture.
