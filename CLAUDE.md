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
- A camada `domain` é Dart puro: sem `package:flutter`, sem `dart:io`, sem `package:vm_service`, sem nenhum pacote externo.
- Um contexto só enxerga outro pelo arquivo `public.dart` dele (eventos publicados e DTOs de consulta). Nunca importe `domain/` ou `infrastructure/` de outro contexto.
- Tipos do `package:vm_service` e da API do VS Code param na camada `infrastructure` (anticorruption layer). Converta para tipos do domínio na fronteira.
- Use os nomes do [glossário](docs/domain/ubiquitous-language.md). Termo novo entra primeiro no glossário, via spec.

## 3. Invariantes do produto que nenhum código pode violar

- O Flask **nunca** exerce controle de execução (pause, resume, step, breakpoints, kill) no VM Service: isso pertence ao VS Code. A lista completa de métodos proibidos está na [SPEC-0002, seção 7](specs/SPEC-0002-debug-session-attachment.md#7-contratos-externos).
- O Flask **nunca** exige mudança no código, nas dependências ou no build do app inspecionado.
- O Flask usa a URI do VM Service recebida do IDE (que aponta para o DDS) e nunca tenta iniciar outro DDS.
- O servidor da bridge escuta apenas em `127.0.0.1` e exige o token de bridge em toda conexão.
- Nenhum dado do app inspecionado sai da máquina.

## 4. Testes

- Todo critério de aceite (`CA-xx`) de uma spec tem pelo menos um teste cujo nome cita o id: `SPEC-0004 CA-03: ...`.
- Domínio: testes unitários puros. Aplicação: testes com fakes das portas. Infraestrutura: testes de integração contra `fixtures/sample_app` rodando de verdade.
- Convenções completas em [docs/process/conventions.md](docs/process/conventions.md).

## 5. Idioma

- Documentação, specs, ADRs e mensagens de commit: português do Brasil.
- Código (identificadores, comentários no código): inglês. O glossário mapeia cada termo para o nome usado no código.
