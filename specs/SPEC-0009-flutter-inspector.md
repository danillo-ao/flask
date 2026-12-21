# SPEC-0009 — Flutter inspector

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Inspector |
| Criada em | 2026-12-19 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Para entender por que uma tela ficou como ficou, o desenvolvedor precisa ver a árvore de widgets em execução, as propriedades de cada widget, o tamanho e as restrições do render object e onde no código o widget foi criado. O framework Flutter já expõe tudo isso pelas extensões de serviço `ext.flutter.inspector.*` em modo debug.

## 2. Objetivo

Para a sessão ativa em debug, o Flask mostra a árvore de widgets do app (por padrão só os widgets criados pelo projeto do usuário), as propriedades e o layout (tamanho, restrições, flex) do widget selecionado e uma prévia em imagem dele. O usuário pode ativar o modo de seleção para escolher um widget tocando no app, e abrir no VS Code a linha onde o widget foi criado. A árvore se atualiza a cada hot reload.

## 3. Fora de escopo

- Editar propriedades ou layout do widget no app (o "layout explorer" editável do DevTools).
- Overlays de depuração (debug paint, repaint rainbow etc.): são da [SPEC-0007](SPEC-0007-frame-performance.md).
- Inspector em modo profile (as extensões não são registradas).
- Árvore de semântica (é da SPEC-0012).
- Árvore de render objects completa fora do caminho do widget selecionado.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Árvore de widgets | `WidgetTree` | Snapshot da hierarquia de widgets do app alvo num instante, como o inspector do framework a descreve. |
| Nó de widget | `WidgetNode` | Um widget da árvore: id no inspector, tipo, descrição, local de criação e filhos. |
| Widget do projeto | `createdByLocalProject` | Widget cuja criação está num arquivo do projeto do usuário, não do SDK nem de pacotes. |
| Modo de seleção | `selectMode` | Estado em que um toque no app seleciona o widget sob o dedo em vez de chegar ao app. |
| Grupo de objetos | `ObjectGroup` | Nome sob o qual o inspector do framework retém referências; liberado ao descartar o grupo. |

## 5. Modelo de domínio

**Value object `WidgetNode`**: `valueId` (string do inspector), `widgetRuntimeType`, `description`, `creationLocation?: SourceLocation`, `createdByLocalProject: bool`, `hasChildren: bool`, `children: List<WidgetNode>`.

**Agregado `WidgetTree`** (um por sessão)

- Campos: `root?`, `group: ObjectGroup`, `selectedId?`, `summaryOnly: bool` (padrão `true`), `generation` (incrementa a cada recarga).
- Invariantes:
  - `selectedId`, quando presente, existe na árvore atual; se a árvore recarregada não o contém, a seleção é limpa.
  - Uma árvore nova sempre usa um grupo novo; o grupo anterior é descartado depois que a nova chega (nunca antes).
- Eventos: `WidgetTreeLoaded`, `WidgetSelected`, `WidgetSelectionCleared`.

**Value object `WidgetDetails`**: `properties: List<(name, description, level)>` e `layout?: (width, height, constraints: (minW, maxW, minH, maxH), flexFactor?, flexFit?)`.

**Value object `WidgetPreview`**: PNG do widget selecionado.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Carregar árvore | `SessionConnected` (debug), `IsolateReloaded`, `MainIsolateChanged`, usuário clica em "Atualizar" | `WidgetTreeLoaded` |
| Alternar "só meus widgets" | Usuário | Recarrega a árvore com `summaryOnly` invertido |
| Selecionar widget na árvore | Usuário | `WidgetSelected`; avisa o framework da seleção; carrega detalhes, layout e prévia |
| Ativar/desativar modo de seleção | Usuário | Liga ou desliga o modo de seleção no app |
| Seleção feita no app | Evento `Inspect` no stream `Debug` | Busca o widget selecionado; `WidgetSelected` |
| Abrir no editor | Usuário, com widget que tem `creationLocation` | Publica `SourceLocationRequested` |
| Descartar | `SessionDisconnected` ou nova árvore carregada | Descarta o grupo de objetos anterior |

## 7. Contratos externos

Todas as chamadas vão ao isolate principal. Parâmetros de extensão são strings.

| Chamada | Parâmetros | Uso |
|---|---|---|
| `ext.flutter.inspector.getRootWidgetTree` | `groupName`, `isSummaryTree`, `withPreviews: 'false'`, `fullDetails: 'false'` | Árvore. Se a extensão não estiver registrada, usa `ext.flutter.inspector.getRootWidgetSummaryTree` (`objectGroup`) quando `summaryOnly`, senão `ext.flutter.inspector.getRootWidget` |
| `ext.flutter.inspector.getDetailsSubtree` | `objectGroup`, `arg: valueId`, `subtreeDepth: '2'` | Filhos de um nó não expandido |
| `ext.flutter.inspector.getProperties` | `objectGroup`, `arg: valueId` | Propriedades |
| `ext.flutter.inspector.getLayoutExplorerNode` | `groupName`, `id: valueId`, `subtreeDepth: '1'` | Tamanho, restrições e flex |
| `ext.flutter.inspector.screenshot` | `id`, `width: '400'`, `height: '400'`, `margin: '0'`, `maxPixelRatio: '2'`, `debugPaint: 'false'` | Prévia em PNG (base64) |
| `ext.flutter.inspector.setSelectionById` | `objectGroup`, `arg: valueId` | Sincroniza a seleção com o framework |
| `ext.flutter.inspector.getSelectedSummaryWidget` | `objectGroup`, `arg: selectedId?` | Widget selecionado depois de um toque no app |
| `ext.flutter.inspector.show` | `enabled` | Modo de seleção |
| `ext.flutter.inspector.disposeGroup` | `objectGroup` | Libera o grupo anterior |
| `streamListen('Debug')`, `kind == 'Inspect'` | — | Seleção feita no app |

Nomes de grupo: `flask.inspector.<generation>`. A chegada de outros eventos do stream `Debug` (pausas) é ignorada por este contexto.

`creationLocation` vem como `{file, line, column}`; `file` é uma URI `file:` e vira `SourceLocation`.

## 8. Interface

- Painel em duas colunas: árvore à esquerda (virtualizada, expansível, com ícone por tipo comum e destaque nos widgets do projeto); detalhes do selecionado à direita (prévia, layout com caixa de restrições, tabela de propriedades).
- Barra com: "Selecionar widget no app" (switch), "Só meus widgets" (switch, ligado), "Atualizar", campo de busca por tipo ou descrição (filtra a árvore carregada, sem nova chamada).
- Duplo clique num nó com local de criação abre no VS Code.
- Estados: carregando ("Lendo a árvore de widgets…"); erro (mensagem da chamada que falhou e "Atualizar"); vazio em profile ("O inspector só funciona em modo debug.").

## 9. Requisitos não funcionais

- Árvore de até 5 000 nós carregada e exibida em menos de 1 s com o app em simulador local.
- Seleção na árvore → detalhes e layout visíveis em menos de 300 ms (a prévia pode chegar depois).
- Nenhum grupo de objetos fica retido depois de `SessionDisconnected`.

## 10. Critérios de aceite

- **CA-01** — Dado o `sample_app` em debug, quando a sessão conecta, então `WidgetTreeLoaded` traz uma árvore cuja raiz contém um nó `MaterialApp` com `createdByLocalProject = true`.
- **CA-02** — Dado um VM Service falso sem `ext.flutter.inspector.getRootWidgetTree`, quando a árvore é carregada com `summaryOnly = true`, então `ext.flutter.inspector.getRootWidgetSummaryTree` é chamado.
- **CA-03** — Dada uma árvore da geração 1, quando a geração 2 chega, então `disposeGroup` é chamado com `flask.inspector.1` depois do carregamento da geração 2, e nunca antes.
- **CA-04** — Dado um widget selecionado que não existe na árvore recarregada, então `WidgetSelectionCleared` é emitido.
- **CA-05** — Dado um nó selecionado, então `setSelectionById`, `getProperties` e `getLayoutExplorerNode` são chamados com o seu `valueId`.
- **CA-06** — Dado um JSON de layout com `constraints` `{minWidth: 0, maxWidth: 390, minHeight: 0, maxHeight: Infinity}`, então `maxHeight` é ilimitado no domínio, não um erro de parse.
- **CA-07** — Dado o switch "Selecionar widget no app" ligado, então `ext.flutter.inspector.show` é chamado com `enabled: 'true'`.
- **CA-08** — Dado um evento `Inspect` no stream `Debug`, então `getSelectedSummaryWidget` é chamado e o widget retornado vira o selecionado.
- **CA-09** — Dado um nó com `creationLocation` `{file: 'file:///p/lib/main.dart', line: 12, column: 5}`, quando o usuário dá duplo clique, então `SourceLocationRequested` sai com linha 12 e coluna 5.
- **CA-10** — Dada uma sessão em profile, então nenhuma extensão `ext.flutter.inspector.*` é chamada e o estado vazio de profile aparece.
- **CA-11** — Dado `IsolateReloaded`, então a árvore é recarregada e `generation` incrementa.
- **CA-12** — Dado o filtro de busca `text`, então só nós cujo tipo ou descrição contém `text` (sem diferenciar maiúsculas) e seus ancestrais ficam visíveis, sem nova chamada ao VM Service.
