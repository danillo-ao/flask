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
| [SPEC-0001](SPEC-0001-ide-bridge.md) | Bridge entre VS Code e Flask | Bridge | Implementada | — | 0015, 0023, 0024, 0025, 0026 |
| [SPEC-0002](SPEC-0002-debug-session-attachment.md) | Anexação à sessão de debug | Session | Implementada | 0001 | 0019, 0024, 0025, 0026, 0039, 0040 |
| [SPEC-0003](SPEC-0003-debug-console.md) | Debug console | Console | Implementada | 0002 | 0011, 0029, 0030 |
| [SPEC-0004](SPEC-0004-network-inspector.md) | Inspetor de network | Network | Implementada | 0002 | 0027, 0028, 0034, 0036, 0037 |
| [SPEC-0005](SPEC-0005-cpu-profiler.md) | CPU profiler | CPU Profiler | Implementada | 0002 | — |
| [SPEC-0006](SPEC-0006-memory-monitor.md) | Monitor de memória | Memory | Implementada | 0002 | 0008, 0032 |
| [SPEC-0007](SPEC-0007-frame-performance.md) | Performance de frames | Performance | Implementada | 0002 | 0010, 0031, 0033 |
| [SPEC-0008](SPEC-0008-memory-chart-inspection.md) | Inspeção do gráfico de memória por hover e clique | Memory | Implementada | 0006 | — |
| [SPEC-0009](SPEC-0009-flutter-inspector.md) | Flutter inspector | Inspector | Implementada | 0002 | 0018, 0020, 0033 |
| [SPEC-0010](SPEC-0010-enhanced-tracing-and-rebuild-stats.md) | Rastreamento aprimorado, rebuild stats e exportação de timeline | Performance | Implementada | 0007 | 0033 |
| [SPEC-0011](SPEC-0011-structured-logging.md) | Logging estruturado | Console | Implementada | 0003 | 0029, 0030 |
| [SPEC-0012](SPEC-0012-accessibility-audit.md) | Auditoria de acessibilidade pela árvore de semântica | Accessibility | Implementada | 0002 | — |
| [SPEC-0013](SPEC-0013-app-size-analysis.md) | Análise de tamanho do app | App Size | Implementada | — | — |
| [SPEC-0014](SPEC-0014-deep-link-validation.md) | Validação local de deep links | Deep Links | Implementada | 0001 | — |
| [SPEC-0015](SPEC-0015-dtd-tools.md) | Ferramentas do Dart Tooling Daemon | DTD | Proposta | 0001 | — |
| [SPEC-0016](SPEC-0016-shared-preferences.md) | Inspetor de shared_preferences | Shared Preferences | Proposta | 0002 | — |
| [SPEC-0017](SPEC-0017-call-stack.md) | Call stack de isolates pausados | Call Stack | Implementada | 0002 | — |
| [SPEC-0018](SPEC-0018-inspector-creation-location.md) | Local de criação dos widgets na árvore do inspector | Inspector | Implementada | 0009 | — |
| [SPEC-0019](SPEC-0019-late-build-mode-detection.md) | Modo de build detectado depois da conexão | Session | Implementada | 0002 | — |
| [SPEC-0020](SPEC-0020-inspector-preview-on-demand.md) | Prévia do widget sob demanda no inspector | Inspector | Implementada | 0009 | — |
| [SPEC-0021](SPEC-0021-continuous-cpu-usage.md) | Uso de CPU contínuo do isolate principal | CPU Profiler | Proposta | 0005 | — |
| [SPEC-0022](SPEC-0022-session-overview.md) | Visão geral da sessão | Overview | Proposta | 0003, 0004, 0006, 0007, 0021 | — |
| [SPEC-0023](SPEC-0023-bridge-health-screen.md) | Tela da bridge com a saúde dos vínculos | Bridge | Implementada | 0001 | — |
| [SPEC-0024](SPEC-0024-start-debugging-from-flask.md) | Iniciar o app em debug pelo VS Code a partir do Flask | Bridge | Implementada | 0001, 0002 | — |
| [SPEC-0025](SPEC-0025-hot-reload-through-ide.md) | Hot reload e hot restart pelo VS Code | Bridge | Proposta | 0001, 0002 | — |
| [SPEC-0026](SPEC-0026-session-device-and-versions.md) | Dispositivo e versões da sessão | Session | Implementada | 0001, 0002 | — |
| [SPEC-0027](SPEC-0027-network-har-and-curl.md) | Exportar HAR e copiar requisição como cURL | Network | Implementada | 0004 | — |
| [SPEC-0028](SPEC-0028-network-table-summary-and-filters.md) | Resumo, filtros de erro e lentidão, tipo e credenciais mascaradas | Network | Implementada | 0004 | — |
| [SPEC-0029](SPEC-0029-export-and-persist-logs.md) | Exportar logs e gravá-los em disco | Console | Implementada | 0003, 0011 | — |
| [SPEC-0030](SPEC-0030-console-level-counts-and-grouping.md) | Contagem por nível e logger, e agrupamento por logger | Console | Implementada | 0003, 0011 | — |
| [SPEC-0031](SPEC-0031-slowest-frames.md) | Ranking dos frames mais lentos | Performance | Implementada | 0007, 0010 | — |
| [SPEC-0032](SPEC-0032-class-retaining-path.md) | Caminho de retenção de uma instância por classe | Memory | Implementada | 0006 | — |
| [SPEC-0033](SPEC-0033-inspector-toolbar-shortcuts.md) | Atalhos na barra do inspector: expandir tudo, debug paint e rebuilds | Inspector | Implementada | 0007, 0009, 0010, 0018 | — |
| [SPEC-0034](SPEC-0034-network-detail-placement.md) | Posição do painel de detalhes das requisições | Network | Implementada | 0004 | — |
| [SPEC-0035](SPEC-0035-about-and-self-update.md) | Aba Sobre e atualização automática | Update | Implementada | — | 0041 |
| [SPEC-0036](SPEC-0036-network-group-by-base-url.md) | Agrupar requisições por base URL | Network | Implementada | 0004 | 0038 |
| [SPEC-0037](SPEC-0037-network-detail-tabs-in-english.md) | Nomes das abas do detalhe da requisição em inglês | Network | Implementada | 0004 | — |
| [SPEC-0038](SPEC-0038-network-group-header-band.md) | Cabeçalho de grupo destacado na tabela de requisições | Network | Implementada | 0036 | — |
| [SPEC-0039](SPEC-0039-collapsible-sidebar.md) | Recolher o menu lateral até os ícones | Session | Implementada | 0002, 0035 | 0040, 0041 |
| [SPEC-0040](SPEC-0040-floating-app-picker.md) | Seletor flutuante de apps | Session | Implementada | 0002, 0026, 0039 | — |
| [SPEC-0041](SPEC-0041-settings-tab.md) | Aba Configurações | Settings | Implementada | 0034, 0035, 0039 | 0042 |
| [SPEC-0042](SPEC-0042-settings-tab-layout.md) | Aba Configurações em painéis por seção | Settings | Implementada | 0041 | — |

## Ordem sugerida de implementação

1. **Spike** da premissa da SPEC-0001 (evento `dart.debuggerUris` no adapter DAP).
2. SPEC-0001 e SPEC-0002: sem elas nenhuma ferramenta funciona.
3. SPEC-0003 (console): valida o pipeline de streams de ponta a ponta.
4. SPEC-0004, 0005, 0006, 0007: independentes entre si, podem ser feitas em paralelo.
5. Spikes das premissas da SPEC-0015 (URI do DTD no Dart-Code) e da SPEC-0016 (API de apoio do `shared_preferences`) antes de aprová-las.
6. SPEC-0009, 0011, 0012, 0013, 0014, 0016 e 0017: independentes entre si. SPEC-0010 depois da 0007; SPEC-0015 depois do seu spike.
7. Specs 0021–0033 (vindas do artefato de referência): spikes das premissas da 0021 (amostras com isolate ocioso) e da 0025 (requisições `hotReload`/`hotRestart` no adapter DAP) antes de aprová-las. A 0022 depende da 0021; a 0028 (CA-08) pressupõe a 0027. As demais são independentes entre si.
