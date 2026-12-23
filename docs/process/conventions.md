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
| infrastructure | Integração em `tests/` | VM Service falso e cliente WebSocket real na bridge. Conferência contra um app Flutter rodando de verdade (qualquer projeto, sem mudança nele) é manual, antes de cada release |
| presentation | Unitário das funções puras de formatação e rótulos | Nenhuma (`egui` não tem widget tests; a UI é conferida a olho) |
| extensão | Unitário + `@vscode/test-electron` | Servidor de bridge falso |

- O nome do teste começa com o id do critério de aceite: `fn spec_0004_ca_03_exibe_status_500_em_vermelho()`.
- Teste que depende de tempo usa intervalos curtos injetados (`poll_interval`, `handshake_timeout`) e espera por condição (`wait_until`), nunca `sleep` fixo para sincronizar.
- O repositório não tem app Flutter de exemplo. Os testes manuais (`#[ignore]`) se conectam ao app que estiver rodando, pela URI do VM Service em `FLASK_VM_SERVICE_URI` (ou pelo caminho do projeto em `FLASK_FLUTTER_PROJECT`), e cada um diz no comentário qual tela ou sinal o app precisa ter. Um critério de aceite que cita o `sample_app` é conferido num app equivalente.

## Release

A release é feita localmente com `make release` (`scripts/release.sh`), sem CI:

1. Suba a versão em `apps/flask/Cargo.toml` e rode `cargo check` em `apps/flask` para atualizar o `Cargo.lock`. Se a extensão mudou desde a última release (`src/`, `package.json` ou `tsconfig.json`), suba também a versão em `extensions/vscode-flask-bridge/package.json`; as duas versões são independentes. Faça o merge na `main`.
2. Faça a conferência manual contra um app Flutter rodando de verdade (seção Testes).
3. Na `main` limpa e igual a `origin/main`, com `gh auth login` feito, rode `make release`. Para assinar e notarizar o `.dmg` ([ADR-0005](../adr/0005-distribuicao-sem-app-sandbox.md)), defina antes `FLASK_SIGN_IDENTITY` e `FLASK_NOTARY_PROFILE`.

O script sempre gera o instalável `Flask-<versão>.dmg` em `apps/flask/target/dist/`. O `flask-bridge-<versão da extensão>.vsix` só é gerado e publicado quando a extensão mudou desde a tag `v*` anterior (ou na primeira release). Depois ele cria e envia a tag anotada `v<versão>` (versão do app) e publica a release no GitHub com os arquivos gerados e notas a partir dos commits. Com a release publicada, aponta os links de download do `README.md` para ela (o do `.vsix` só quando a release trouxe um), commita e envia para a `main`. Ele para sem criar nada se a tag já existir, se a extensão mudou sem subir de versão ou se a árvore não estiver limpa antes ou depois da build.
