# Regras para agentes neste repositório

Este arquivo vale para qualquer agente de IA (Claude Code, Codex, Copilot etc.). As regras são obrigatórias.

## 1. Specs mandam

- Antes de escrever código, leia a spec que cobre o comportamento em [specs/](specs/README.md). Se não existe spec aprovada para o que foi pedido, **não implemente**: escreva uma spec nova com status `Proposta` e pare para revisão.
- **Uma spec que já está na `main` é imutável.** A única alteração permitida é a linha `Status` da tabela de metadados (e a atualização do índice em `specs/README.md`).
- Qualquer mudança de comportamento, por menor que seja, é uma **spec nova** que declara `Altera:` ou `Substitui:` a spec anterior. Nunca edite a spec antiga para "corrigir".
- O mesmo vale para ADRs em [docs/adr/](docs/adr/README.md).
- Código que diverge de uma spec aprovada é bug no código, não na spec. Se a spec estiver errada, a correção é uma spec nova.
- Processo completo: [docs/process/spec-driven-development.md](docs/process/spec-driven-development.md).

## 2. Arquitetura

- Clean Architecture + DDD, organizada por bounded context: `contexts/<contexto>/{domain,application,infrastructure,presentation}`. Detalhes em [docs/architecture/clean-architecture.md](docs/architecture/clean-architecture.md).
- A camada `domain` é Rust puro: só `std` e tipos do `shared_kernel`. Sem `tokio`, sem `eframe`, sem I/O, sem relógio do sistema. (`serde_json`, `regex` e `url` são tolerados no domínio apenas onde a regra é sobre texto; nunca para I/O.)
- Um contexto só enxerga outro pelo arquivo `public.rs` dele (eventos publicados e DTOs de consulta). Nunca importe `domain`, `application` ou `infrastructure` de outro contexto.
- O protocolo JSON-RPC do VM Service e a API do VS Code ficam na camada `infrastructure` (anticorruption layer). Converta para tipos do domínio na fronteira.
- Use os nomes do [glossário](docs/domain/ubiquitous-language.md). Termo novo entra primeiro no glossário, via spec.

## 3. Invariantes do produto que nenhum código pode violar

- O Flask **nunca** exerce controle de execução (pause, resume, step, breakpoints, kill) no VM Service: isso pertence ao VS Code. A lista completa de métodos proibidos está na [SPEC-0002, seção 7](specs/SPEC-0002-debug-session-attachment.md#7-contratos-externos).
- O Flask **nunca** exige mudança no código, nas dependências ou no build do app inspecionado.
- O Flask usa a URI do VM Service recebida do IDE (que aponta para o DDS) e nunca tenta iniciar outro DDS.
- O servidor da bridge escuta apenas em `127.0.0.1` e exige o token de bridge em toda conexão.
- Nenhum dado do app inspecionado sai da máquina.

## 4. Testes

- Todo critério de aceite (`CA-xx`) de uma spec tem pelo menos um teste cujo nome cita o id: `SPEC-0004 CA-03: ...`.
- Domínio: testes unitários puros (`#[cfg(test)]`). Aplicação e infraestrutura: testes de integração em `apps/flask/tests/` contra um VM Service falso em processo e contra a bridge com WebSocket real. Verificação contra `fixtures/sample_app` rodando de verdade é manual (ver `docs/process/conventions.md`).
- Convenções completas em [docs/process/conventions.md](docs/process/conventions.md).

## 5. Front-end

- Todo ícone vem do Hugeicons, em `apps/flask/assets/icons/`, pelo enum `Icon` ([ADR-0008](docs/adr/0008-icones-hugeicons.md)). Nada de ícone desenhado à mão, emoji ou outro conjunto.
- Todo front-end parte do artefato de referência <https://claude.ai/artifact/GhxefXVXHDMeTLC3wRMCJS#page-dcb81aee8d83> ([ADR-0010](docs/adr/0010-artefato-de-referencia-do-front-end.md)); consulte-o antes de criar ou alterar uma tela.
- Antes de implementar ou alterar front-end, invoque as skills `hallmark`, `ui-ux-pro-max:ui-ux-pro-max`, `design-taste-frontend`, `impeccable` e `emil-design-eng` ([ADR-0009](docs/adr/0009-skills-de-design-para-front-end.md)). Cores, tipografia e componentes ficam em `shared_kernel/theme.rs`.

## 6. Idioma

- Documentação, specs, ADRs e mensagens de commit: português do Brasil.
- Código Rust e TypeScript (identificadores, comentários no código): inglês. O glossário mapeia cada termo para o nome usado no código.
