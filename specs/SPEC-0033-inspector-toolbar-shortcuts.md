# SPEC-0033 — Atalhos na barra do inspector: expandir tudo, debug paint e rebuilds do widget

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Inspector |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0007, SPEC-0009, SPEC-0010, SPEC-0018 |
| Altera | SPEC-0009 (seção 8), SPEC-0007 (seção 5, eventos), SPEC-0010 (seção 5, eventos e consulta) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)), tela "Flutter Inspector", tem na barra "Mostrar bordas" (debug paint) e "Contar rebuilds", tem "Expandir tudo" na árvore e mostra nos detalhes do widget "rebuilds: 24 nesta sessão". Hoje o debug paint e a contagem de rebuilds só existem na tela de performance ([SPEC-0007](SPEC-0007-frame-performance.md) e [SPEC-0010](SPEC-0010-enhanced-tracing-and-rebuild-stats.md)), e a árvore só abre nó a nó.

A SPEC-0009 deixa os overlays fora do inspector porque eles pertencem a Performance. Esta spec não muda o dono: o inspector só mostra o mesmo controle e pede a mudança pelo contexto Performance, por evento. O rótulo "Debug paint" do artefato, ao lado de "Mostrar bordas", é o mesmo overlay e não ganha um segundo controle.

## 2. Objetivo

Na barra do inspector, o usuário liga e desliga "Mostrar bordas" (debug paint) e "Contar rebuilds", com o mesmo estado que a tela de performance mostra. Um botão "Expandir tudo" abre todos os nós da árvore carregada. Com a contagem ligada, os detalhes do widget selecionado mostram quantos rebuilds ele teve desde que a contagem foi zerada.

## 3. Fora de escopo

- Outros overlays (performance overlay, repaint rainbow) na barra do inspector.
- Contar rebuilds de widgets sem local de criação.
- "Cores e estilos" (tema herdado) e a prévia da tela inteira do artefato.
- Mudar como a SPEC-0010 coleta os rebuilds.

## 4. Termos novos

Nenhum. Usa "Rebuild stats" e "Extensão de serviço" do glossário.

## 5. Modelo de domínio

Sem agregado novo no inspector. O estado dos controles é lido do contexto Performance pelo `public.rs` dele:

- Performance publica `OverlayChanged(sessionId, overlay, on)` quando um overlay muda e `RebuildCountingChanged(sessionId, on)` quando a contagem de rebuilds liga ou desliga, venha a mudança de qualquer tela. Também expõe a consulta `rebuild_count(sessionId, location) -> Option<u32>` com o total desde o último "Zerar".
- O inspector publica `OverlayToggleRequested(sessionId, debugPaint, on)` e `RebuildCountingToggleRequested(sessionId, on)`; Performance aplica pela extensão de serviço como nas SPEC-0007 e 0010 e responde com o evento de mudança.
- A correspondência entre widget e rebuild stats é pelo local de criação (`file`, `line`, `column`) da [SPEC-0018](SPEC-0018-inspector-creation-location.md).

**`InspectorTree`** (SPEC-0009) ganha `expand_all()`: marca como expandidos todos os nós já carregados.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Ligar bordas | Usuário usa "Mostrar bordas" | `OverlayToggleRequested(debugPaint)`; o controle reflete o `OverlayChanged` |
| Ligar contagem | Usuário usa "Contar rebuilds" | `RebuildCountingToggleRequested`; o controle reflete o `RebuildCountingChanged` |
| Expandir tudo | Usuário clica "Expandir tudo" | Todos os nós carregados ficam abertos |
| Mostrar rebuilds | Widget selecionado com contagem ligada | Consulta `rebuild_count` pelo local de criação |

## 7. Contratos externos

Nenhum novo no VM Service. As extensões `ext.flutter.debugPaint` e `ext.flutter.inspector.trackRebuildDirtyWidgets` continuam chamadas só pelo contexto Performance.

## 8. Interface

- Barra do inspector: interruptores "Mostrar bordas" e "Contar rebuilds" depois de "Selecionar widget no app"; em `profile`, desabilitados com a dica da SPEC-0010.
- Cabeçalho da árvore: botão "Expandir tudo" (vira "Recolher tudo" quando tudo está aberto).
- Detalhes do widget: linha "rebuilds · N desde que a contagem foi zerada"; com a contagem desligada, "ligue Contar rebuilds"; sem local de criação, a linha não aparece.

## 9. Requisitos não funcionais

- O controle reflete a mudança em menos de 300 ms depois do evento de mudança.
- "Expandir tudo" numa árvore de 5 000 nós responde em menos de 100 ms.

## 10. Critérios de aceite

- **CA-01** — Dado "Mostrar bordas" ligado no inspector, então `OverlayToggleRequested(debugPaint, true)` é publicado e o inspector não chama `ext.flutter.debugPaint` diretamente; com "Contar rebuilds", `RebuildCountingToggleRequested(true)` é publicado e o inspector não chama `trackRebuildDirtyWidgets`.
- **CA-02** — Dado o debug paint ligado pela tela de performance, então o interruptor do inspector aparece ligado.
- **CA-03** — Dada uma árvore com nós recolhidos, quando o usuário clica "Expandir tudo", então todos os nós carregados ficam abertos.
- **CA-04** — Dada a contagem ligada e um widget criado em `produto_card.dart:42:12` com 24 rebuilds, então os detalhes mostram 24.
- **CA-05** — Dado "Zerar" na tela de performance, então os detalhes do widget voltam a 0.
- **CA-06** — Dada a contagem desligada, então os detalhes mostram "ligue Contar rebuilds".
- **CA-07** — Dado o contexto Inspector, então ele não importa `domain`, `application` nem `infrastructure` de Performance (verificado por teste de arquitetura).
