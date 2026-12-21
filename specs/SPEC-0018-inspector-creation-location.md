# SPEC-0018 — Local de criação dos widgets na árvore do inspector

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Inspector |
| Criada em | 2026-12-20 |
| Depende de | SPEC-0009 |
| Altera | SPEC-0009 |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A [SPEC-0009](SPEC-0009-flutter-inspector.md), seção 7, pede a árvore com `ext.flutter.inspector.getRootWidgetTree` e `fullDetails: 'false'`. Conferido contra o `fixtures/sample_app` rodando de verdade (Flutter 3.50.1, Dart 3.14.0), com `fullDetails: 'false'` o framework devolve cada nó só com `valueId`, `description`, `widgetRuntimeType`, `createdByLocalProject`, `shouldIndent` e `children`. Os campos `creationLocation` e `hasChildren` só vêm com `fullDetails: 'true'`.

Por isso o "Abrir no VS Code" da SPEC-0009 (duplo clique e o botão do painel de detalhes, CA-09) nunca funciona contra um app real. Ele só passa contra o VM Service falso, que devolve `creationLocation` mesmo assim.

## 2. Objetivo

A árvore de widgets traz o local de criação de cada widget. Assim, o duplo clique num nó e o botão "Abrir no VS Code" abrem no editor a linha onde o widget foi criado, com o app real.

## 3. Fora de escopo

- Qualquer outra mudança na SPEC-0009: os grupos de objetos, a seleção, o modo de seleção, a prévia e os fallbacks da seção 7 ficam como estão.
- Mostrar outros campos que `fullDetails: 'true'` traz (`style`, `stateful`, `locationId`).

## 4. Termos novos

Nenhum.

## 5. Modelo de domínio

Sem mudança. `WidgetNode.creationLocation` continua opcional. Um nó sem `creationLocation` (widgets criados fora de arquivos com rastreio) segue sem a ação de abrir no editor.

## 6. Casos de uso

Sem mudança em relação à SPEC-0009.

## 7. Contratos externos

Substitui uma linha da tabela da SPEC-0009, seção 7:

| Chamada | Parâmetros | Uso |
|---|---|---|
| `ext.flutter.inspector.getRootWidgetTree` | `groupName`, `isSummaryTree`, `withPreviews: 'false'`, `fullDetails: 'true'` | Árvore, com `creationLocation` e `hasChildren` em cada nó. Os fallbacks da SPEC-0009 continuam iguais |

## 8. Interface

Sem mudança. A etiqueta `arquivo:linha` no painel de detalhes e o botão "Abrir no VS Code (arquivo:linha)" aparecem para todo widget que tem local de criação.

## 9. Requisitos não funcionais

O limite da SPEC-0009 continua valendo: árvore de até 5 000 nós carregada e exibida em menos de 1 s com o app em simulador local, agora com `fullDetails: 'true'`.

## 10. Critérios de aceite

- **CA-01** — Dada uma sessão em debug, quando a árvore é carregada, então `ext.flutter.inspector.getRootWidgetTree` é chamado com `fullDetails: 'true'`.
- **CA-02** — Dado o `sample_app` em debug, quando a sessão conecta, então o nó `SampleApp` da árvore tem `creationLocation` com `file` terminando em `lib/main.dart`.
