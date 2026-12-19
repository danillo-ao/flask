# Specs

Fonte da verdade do comportamento do Flask. Antes de ler ou escrever uma spec, leia [o processo](../docs/process/spec-driven-development.md).

- Specs mescladas na `main` são **imutáveis**: só a linha `Status` muda.
- Mudança de comportamento = spec nova com `Altera:` ou `Substitui:`.
- O comportamento vigente de uma funcionalidade é a spec original mais as que a alteram (coluna "Alterada por").
- Nova spec: copie [_template.md](_template.md) com o próximo número livre.

Este índice **não** é imutável: atualize-o no mesmo PR que cria uma spec ou muda um status.

## Índice

| Spec | Título | Contexto | Status | Depende de | Alterada por |
|---|---|---|---|---|---|
| [SPEC-0001](SPEC-0001-ide-bridge.md) | Bridge entre VS Code e Flask | Bridge | Implementada | — | — |
| [SPEC-0002](SPEC-0002-debug-session-attachment.md) | Anexação à sessão de debug | Session | Implementada | 0001 | — |
| [SPEC-0003](SPEC-0003-debug-console.md) | Debug console | Console | Implementada | 0002 | — |
| [SPEC-0004](SPEC-0004-network-inspector.md) | Inspetor de network | Network | Implementada | 0002 | — |
| [SPEC-0005](SPEC-0005-cpu-profiler.md) | CPU profiler | CPU Profiler | Implementada | 0002 | — |
| [SPEC-0006](SPEC-0006-memory-monitor.md) | Monitor de memória | Memory | Implementada | 0002 | 0008 |
| [SPEC-0007](SPEC-0007-frame-performance.md) | Performance de frames | Performance | Proposta | 0002 | — |
| [SPEC-0008](SPEC-0008-memory-chart-inspection.md) | Inspeção do gráfico de memória por hover e clique | Memory | Proposta | 0006 | — |

## Ordem sugerida de implementação

1. **Spike** da premissa da SPEC-0001 (evento `dart.debuggerUris` no adapter DAP).
2. SPEC-0001 e SPEC-0002: sem elas nenhuma ferramenta funciona.
3. SPEC-0003 (console): valida o pipeline de streams de ponta a ponta.
4. SPEC-0004, 0005, 0006, 0007: independentes entre si, podem ser feitas em paralelo.
