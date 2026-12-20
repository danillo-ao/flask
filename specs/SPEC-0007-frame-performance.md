# SPEC-0007 — Performance de frames

| Campo | Valor |
|---|---|
| Status | Em implementação |
| Contexto | Performance |
| Criada em | 2026-12-18 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Travadas visíveis (jank) acontecem quando um frame leva mais que o orçamento do display. O Flutter já publica o tempo de cada frame pelo VM Service; o desenvolvedor precisa vê-los em tempo real, identificar os lentos e entender o que aconteceu dentro deles.

## 2. Objetivo

Para a sessão ativa, o Flask mostra um gráfico de barras com o tempo de build (UI) e de raster de cada frame, destaca frames com jank segundo a taxa de atualização real do display, mostra os eventos de timeline de um frame selecionado e permite ligar e desligar os overlays de depuração do Flutter.

## 3. Fora de escopo

- Análise automática de causa (sugestões tipo "use const").
- Visão de timeline completa estilo Perfetto.
- Rebuild stats por widget (`ext.flutter.profileWidgetBuilds` só como liga/desliga do overlay).
- Shader compilation jank específico (Impeller/SkSL).

## 4. Termos novos

Nenhum. Usa: Frame, Taxa de atualização, Orçamento de frame, Jank, Timeline.

## 5. Modelo de domínio

**Value object `RefreshRate`**: Hz > 0; `frameBudget = 1 000 000 / Hz` µs. Padrão quando desconhecida: 60 Hz.

**Entidade `FrameTiming`**: `number`, `startTime: Micros`, `elapsed`, `build`, `raster`, `vsyncOverhead` (µs).

- `isJank = build > frameBudget || raster > frameBudget`.

**Agregado `FrameTimeline`** (um por sessão)

- Campos: `refreshRate`, `frames` (até **3 600** mais recentes), `paused: bool`.
- Invariante: `number` único; frame repetido substitui o anterior.
- Derivados: `jankCount`, `jankPercent`, `avgBuild`, `avgRaster`, `p90Build`, `p90Raster` sobre os frames retidos.
- Eventos: `FrameRecorded`, `RefreshRateDetected`.

**Value object `TimelineTrace`**: eventos `(name, category, threadName, start, duration)` de um intervalo.

**Value object `DebugOverlays`**: `performanceOverlay`, `debugPaint`, `repaintRainbow`, `widgetBuildCounts` (booleanos).

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Registrar frames | Stream `Extension`, `Flutter.Frame` | `FrameRecorded` |
| Detectar taxa de atualização | `SessionConnected` e `MainIsolateChanged` | `RefreshRateDetected` |
| Ver timeline de um frame | Usuário seleciona barra | Busca eventos no intervalo do frame |
| Alternar overlay | Usuário | Chama a extensão correspondente no app |
| Pausar | Usuário | Para de adicionar frames ao gráfico; os novos são descartados |
| Limpar | Usuário | Remove frames retidos |

## 7. Contratos externos

| Chamada | Uso |
|---|---|
| `streamListen('Extension')`, `extensionKind == 'Flutter.Frame'` | `extensionData`: `number`, `startTime`, `elapsed`, `build`, `raster`, `vsyncOverhead` |
| `_flutter.listViews` → `_flutter.getDisplayRefreshRate {viewId}` | `fps` do primeiro view; falha → 60 Hz |
| `setVMTimelineFlags(['Dart', 'Embedder', 'GC'])` | Na conexão, para ter eventos de timeline |
| `getVMTimeline(timeOriginMicros, timeExtentMicros)` | `traceEvents` (formato Chrome trace) do intervalo `[startTime, startTime + elapsed]` |
| `ext.flutter.showPerformanceOverlay {enabled}` | Overlay de performance |
| `ext.flutter.debugPaint {enabled}` | Debug paint |
| `ext.flutter.repaintRainbow {enabled}` | Repaint rainbow |
| `ext.flutter.profileWidgetBuilds {enabled}` | Contagem de builds |

O estado inicial dos overlays é lido chamando cada extensão sem `enabled`. Extensões não registradas (ex.: `debugPaint` em profile) deixam o controle correspondente desabilitado.

Na desconexão, o Flask não restaura flags de timeline nem overlays: o app já está encerrando ou é de outro cliente.

## 8. Interface

- Gráfico de barras agrupadas (UI e raster) por frame, linha horizontal no orçamento, barras com jank em vermelho. Rola em tempo real; mostra os últimos 300 frames, com scroll até 3 600.
- Resumo: FPS médio, % de jank, médias e p90 de build e raster, taxa de atualização detectada.
- Ao selecionar um frame: lista de eventos de timeline agrupada por thread, ordenada por início, com duração; eventos acima de 1 ms destacados.
- Painel de overlays com quatro switches.
- Aviso em `debug`: "Tempos em modo debug não representam produção. Use profile."
- Estado vazio: "Nenhum frame ainda. Interaja com o app."

## 9. Requisitos não funcionais

- Do frame no app à barra no gráfico: p95 abaixo de 300 ms.
- Gráfico a 60 fps com 120 frames/s chegando (displays de 120 Hz).

## 10. Critérios de aceite

- **CA-01** — Dado `RefreshRate(60)`, então `frameBudget = 16 667 µs` (arredondado).
- **CA-02** — Dado `RefreshRate(120)` e um frame com `build = 9 000 µs`, `raster = 3 000 µs`, então `isJank = true`.
- **CA-03** — Dado `_flutter.getDisplayRefreshRate` com erro, então a taxa usada é 60 Hz.
- **CA-04** — Dado um evento `Flutter.Frame` com `number = 10`, quando chega outro com `number = 10`, então existe um único frame 10, com os dados do segundo.
- **CA-05** — Dados 3 601 frames, então restam os 3 600 mais recentes.
- **CA-06** — Dados frames com build `[10, 20, 30, 40]` ms em 60 Hz, então `jankCount = 3` e `avgBuild = 25 ms`.
- **CA-07** — Dado o `sample_app` na tela de jank proposital em profile, então ao menos um frame com `isJank = true` aparece em até 1 s.
- **CA-08** — Dado um frame selecionado, então `getVMTimeline` é chamado com `timeOriginMicros = startTime` e `timeExtentMicros = elapsed`.
- **CA-09** — Dado o switch "Performance overlay" ligado, então `ext.flutter.showPerformanceOverlay` é chamado com `enabled: true`.
- **CA-10** — Dado um app em profile em que `ext.flutter.debugPaint` não está registrada, então o switch "Debug paint" fica desabilitado.
- **CA-11** — Dado "Pausar", então frames recebidos depois não entram no `FrameTimeline` até retomar.
