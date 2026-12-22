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
| [SPEC-0001](SPEC-0001-ide-bridge.md) | Bridge entre VS Code e Flask | Bridge | Implementada | — | 0015 |
| [SPEC-0002](SPEC-0002-debug-session-attachment.md) | Anexação à sessão de debug | Session | Implementada | 0001 | 0019 |
| [SPEC-0003](SPEC-0003-debug-console.md) | Debug console | Console | Implementada | 0002 | 0011 |
| [SPEC-0004](SPEC-0004-network-inspector.md) | Inspetor de network | Network | Implementada | 0002 | — |
| [SPEC-0005](SPEC-0005-cpu-profiler.md) | CPU profiler | CPU Profiler | Implementada | 0002 | — |
| [SPEC-0006](SPEC-0006-memory-monitor.md) | Monitor de memória | Memory | Implementada | 0002 | 0008 |
| [SPEC-0007](SPEC-0007-frame-performance.md) | Performance de frames | Performance | Implementada | 0002 | 0010 |
| [SPEC-0008](SPEC-0008-memory-chart-inspection.md) | Inspeção do gráfico de memória por hover e clique | Memory | Implementada | 0006 | — |
| [SPEC-0009](SPEC-0009-flutter-inspector.md) | Flutter inspector | Inspector | Implementada | 0002 | 0018, 0020 |
| [SPEC-0010](SPEC-0010-enhanced-tracing-and-rebuild-stats.md) | Rastreamento aprimorado, rebuild stats e exportação de timeline | Performance | Implementada | 0007 | — |
| [SPEC-0011](SPEC-0011-structured-logging.md) | Logging estruturado | Console | Implementada | 0003 | — |
| [SPEC-0012](SPEC-0012-accessibility-audit.md) | Auditoria de acessibilidade pela árvore de semântica | Accessibility | Implementada | 0002 | — |
| [SPEC-0013](SPEC-0013-app-size-analysis.md) | Análise de tamanho do app | App Size | Implementada | — | — |
| [SPEC-0014](SPEC-0014-deep-link-validation.md) | Validação local de deep links | Deep Links | Implementada | 0001 | — |
| [SPEC-0015](SPEC-0015-dtd-tools.md) | Ferramentas do Dart Tooling Daemon | DTD | Proposta | 0001 | — |
| [SPEC-0016](SPEC-0016-shared-preferences.md) | Inspetor de shared_preferences | Shared Preferences | Proposta | 0002 | — |
| [SPEC-0017](SPEC-0017-call-stack.md) | Call stack de isolates pausados | Call Stack | Implementada | 0002 | — |
| [SPEC-0018](SPEC-0018-inspector-creation-location.md) | Local de criação dos widgets na árvore do inspector | Inspector | Implementada | 0009 | — |
| [SPEC-0019](SPEC-0019-late-build-mode-detection.md) | Modo de build detectado depois da conexão | Session | Implementada | 0002 | — |
| [SPEC-0020](SPEC-0020-inspector-preview-on-demand.md) | Prévia do widget sob demanda no inspector | Inspector | Implementada | 0009 | — |

## Ordem sugerida de implementação

1. **Spike** da premissa da SPEC-0001 (evento `dart.debuggerUris` no adapter DAP).
2. SPEC-0001 e SPEC-0002: sem elas nenhuma ferramenta funciona.
3. SPEC-0003 (console): valida o pipeline de streams de ponta a ponta.
4. SPEC-0004, 0005, 0006, 0007: independentes entre si, podem ser feitas em paralelo.
5. Spikes das premissas da SPEC-0015 (URI do DTD no Dart-Code) e da SPEC-0016 (API de apoio do `shared_preferences`) antes de aprová-las.
6. SPEC-0009, 0011, 0012, 0013, 0014, 0016 e 0017: independentes entre si. SPEC-0010 depois da 0007; SPEC-0015 depois do seu spike.
