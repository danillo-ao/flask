# Architecture Decision Records

ADRs registram decisões de arquitetura com contexto, alternativas e consequências. Seguem a mesma regra das specs: **depois de mescladas na `main`, só o status muda.** Rever uma decisão é escrever uma ADR nova com `Substitui: ADR-NNNN` e mudar o status da antiga para `Substituída por ADR-NNNN`.

Status possíveis: `Proposta`, `Aceita`, `Rejeitada`, `Substituída por ADR-NNNN`.

Formato do arquivo: `docs/adr/NNNN-slug.md`, com as seções Contexto, Decisão, Alternativas consideradas e Consequências.

## Índice

| ADR | Título | Status |
|---|---|---|
| [0001](0001-spec-driven-development-com-specs-imutaveis.md) | Spec Driven Development com specs imutáveis | Proposta |
| [0002](0002-stack-flutter-macos-e-extensao-typescript.md) | App em Flutter para macOS e extensão do VS Code em TypeScript | Substituída por ADR-0007 |
| [0003](0003-descoberta-da-sessao-via-dap.md) | Descoberta da sessão observando o DAP da extensão Dart | Proposta |
| [0004](0004-bridge-local-websocket-json-rpc.md) | Bridge local por WebSocket com JSON-RPC 2.0 e arquivo de descoberta | Proposta |
| [0005](0005-distribuicao-sem-app-sandbox.md) | Distribuição fora da Mac App Store, sem App Sandbox | Proposta |
| [0006](0006-clean-architecture-por-bounded-context.md) | Clean Architecture organizada por bounded context | Proposta |
| [0007](0007-flask-app-em-rust.md) | Flask.app em Rust | Aceita |
| [0008](0008-icones-hugeicons.md) | Ícones do Hugeicons | Aceita |
| [0009](0009-skills-de-design-para-front-end.md) | Skills de design obrigatórias no front-end | Aceita |
| [0010](0010-artefato-de-referencia-do-front-end.md) | Artefato de referência obrigatório no front-end | Aceita |
| [0011](0011-graficos-ao-vivo-movimento-continuo-e-fade-lateral.md) | Gráficos ao vivo: movimento contínuo e fade nas laterais | Aceita |
| [0012](0012-sistema-visual-bancada.md) | Sistema visual "Bancada" | Proposta |
| [0013](0013-atualizacao-pelas-releases-do-github.md) | Atualização automática pelas releases do GitHub | Proposta |
