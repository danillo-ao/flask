# SPEC-0010 — Rastreamento aprimorado, rebuild stats e exportação de timeline

| Campo | Valor |
|---|---|
| Status | Em implementação |
| Contexto | Performance |
| Criada em | 2026-12-19 |
| Depende de | SPEC-0007 |
| Altera | SPEC-0007 (seção 3: rebuild stats por widget deixa de estar fora de escopo) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A [SPEC-0007](SPEC-0007-frame-performance.md) mostra quais frames tiveram jank e os eventos de timeline de cada um. Com ela o desenvolvedor sabe **quando** o frame ficou lento, mas não **quais widgets** reconstruíram nem quanto build, layout e paint cada um custou. O framework só emite esses eventos detalhados quando o rastreamento aprimorado está ligado, e conta rebuilds por widget quando o rastreamento de rebuilds está ligado. A SPEC-0007 deixou rebuild stats fora de escopo; esta spec traz para dentro.

## 2. Objetivo

Na tela de performance, o usuário liga individualmente quatro opções de rastreamento aprimorado (builds de widgets, só widgets do projeto, layouts e paints) e passa a ver esses eventos na timeline do frame. Também liga a contagem de rebuilds e vê uma tabela de widgets com quantos rebuilds tiveram no último frame e no total desde que a contagem foi zerada, com link para o código. Por fim, exporta para um arquivo local a timeline dos frames retidos, num formato que o Perfetto abre.

## 3. Fora de escopo

- Detecção específica de jank de compilação de shader.
- Visualizar o arquivo exportado dentro do Flask (o Perfetto abre).
- Importar timelines.
- Sugestões automáticas de correção.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Rastreamento aprimorado | `EnhancedTracing` | Opções do framework que adicionam à timeline um evento por build de widget, layout ou paint de render object. |
| Rebuild stats | `RebuildStats` | Contagem de rebuilds por local de criação de widget, por frame e acumulada. |

## 5. Modelo de domínio

**Value object `EnhancedTracing`**: `widgetBuilds`, `userWidgetBuilds`, `layouts`, `paints` (booleanos). Invariante: `widgetBuilds` e `userWidgetBuilds` são mutuamente exclusivos; ligar um desliga o outro.

**Value object `RebuildLocation`**: `id: int`, `SourceLocation`, `widgetName?`.

**Agregado `RebuildStats`** (um por sessão)

- Campos: `enabled`, `locations: Map<id, RebuildLocation>`, `lastFrame: Map<id, count>`, `total: Map<id, count>`.
- Invariantes: contagens nunca negativas; uma contagem para um `id` sem localização conhecida é guardada e exibida como "local desconhecido" até a localização chegar.
- Eventos: `RebuildsRecorded`, `RebuildStatsReset`.

**Value object `TimelineExport`**: bytes JSON no formato Chrome trace (`{"traceEvents": [...]}`) cobrindo `[primeiro.startTime, último.startTime + último.elapsed]` dos frames retidos.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Alternar rastreamento aprimorado | Usuário | Chama a extensão correspondente |
| Ler estado inicial | `SessionConnected`, `MainIsolateChanged` | Chama cada extensão sem `enabled` |
| Alternar rebuild stats | Usuário | Liga/desliga o rastreamento de rebuilds; desligar mantém os números |
| Registrar rebuilds | Stream `Extension`, `Flutter.RebuiltWidgets` | `RebuildsRecorded` |
| Zerar | Usuário | `RebuildStatsReset` |
| Exportar timeline | Usuário escolhe arquivo no diálogo do sistema | Busca a timeline do intervalo e grava no arquivo |
| Abrir local | Usuário clica numa linha da tabela | `SourceLocationRequested` |

## 7. Contratos externos

| Chamada | Uso |
|---|---|
| `ext.flutter.profileWidgetBuilds {enabled}` | Builds de todos os widgets |
| `ext.flutter.profileUserWidgetBuilds {enabled}` | Builds só dos widgets do projeto |
| `ext.flutter.profileRenderObjectLayouts {enabled}` | Layouts |
| `ext.flutter.profileRenderObjectPaints {enabled}` | Paints |
| `ext.flutter.inspector.trackRebuildDirtyWidgets {enabled}` | Liga a emissão de `Flutter.RebuiltWidgets` (só debug) |
| `streamListen('Extension')`, `extensionKind == 'Flutter.RebuiltWidgets'` | `extensionData.events`: lista plana `[locationId, count, locationId, count, …]` do frame; `extensionData.newLocations`: por arquivo, lista plana `[id, line, column, …]`; `extensionData.locations`, quando presente, traz também nomes |
| `getVMTimeline(timeOriginMicros, timeExtentMicros)` | Fonte da exportação |

O switch "Widget do projeto" usa `profileUserWidgetBuilds`; os dois de build nunca ficam ligados juntos no app. Extensões não registradas deixam o switch desabilitado (mesma regra da SPEC-0007).

O arquivo exportado é escrito só no caminho que o usuário escolheu; nada é enviado para fora da máquina.

## 8. Interface

- Grupo "Rastreamento aprimorado" ao lado dos overlays da SPEC-0007, com quatro switches e um aviso: "Aumenta o custo de cada frame; os tempos medidos ficam maiores."
- Aba "Rebuilds": switch "Contar rebuilds", botão "Zerar", tabela com widget, arquivo:linha, rebuilds no último frame e total, ordenável, total decrescente por padrão. Vazia: "Ligue a contagem e interaja com o app."
- Em profile, a aba "Rebuilds" mostra "Contagem de rebuilds só funciona em modo debug."
- Botão "Exportar timeline…" na barra da tela; desabilitado sem frames retidos; ao terminar, mostra o caminho gravado; em erro, a mensagem.

## 9. Requisitos não funcionais

- Processar um `Flutter.RebuiltWidgets` com 5 000 pares em menos de 5 ms.
- A exportação de 3 600 frames não bloqueia a interface (roda fora da thread de UI) e grava o arquivo inteiro ou nenhum (escreve num temporário e renomeia).

## 10. Critérios de aceite

- **CA-01** — Dado `userWidgetBuilds = true`, quando o usuário liga `widgetBuilds`, então `profileUserWidgetBuilds` é chamado com `enabled: false` e `profileWidgetBuilds` com `enabled: true`.
- **CA-02** — Dado o switch "Layouts" ligado, então `ext.flutter.profileRenderObjectLayouts` é chamado com `enabled: true`.
- **CA-03** — Dado `events = [1, 3, 2, 1]` e `newLocations = {"file:///p/lib/a.dart": [1, 10, 4, 2, 20, 8]}`, então `lastFrame = {1: 3, 2: 1}` e a localização 2 é `a.dart:20:8`.
- **CA-04** — Dados dois eventos com `events = [1, 3]` e `[1, 2]`, então `total[1] = 5` e `lastFrame[1] = 2`.
- **CA-05** — Dado `events = [9, 1]` sem localização 9 conhecida, então a contagem é guardada e a linha mostra "local desconhecido".
- **CA-06** — Dado "Zerar", então `lastFrame` e `total` ficam vazios e `locations` é mantido.
- **CA-07** — Dado o `sample_app` em debug com a contagem ligada, quando a tela de contador incrementa, então o widget do contador aparece com rebuilds no último frame ≥ 1.
- **CA-08** — Dados frames retidos de `startTime = 1 000` até o último com `startTime = 9 000` e `elapsed = 500`, quando o usuário exporta, então `getVMTimeline` é chamado com `timeOriginMicros = 1 000` e `timeExtentMicros = 8 500`.
- **CA-09** — Dada uma falha de escrita no meio da exportação, então o arquivo de destino não existe ou mantém o conteúdo anterior.
- **CA-10** — Dada uma sessão em profile, então `trackRebuildDirtyWidgets` não é chamado.
