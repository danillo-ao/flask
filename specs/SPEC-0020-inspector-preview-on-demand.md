# SPEC-0020 — Prévia do widget sob demanda no inspector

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

Pela [SPEC-0009](SPEC-0009-flutter-inspector.md), seção 6, selecionar um widget na árvore carrega os detalhes, o layout e a prévia dele. A prévia vem de `ext.flutter.inspector.screenshot`.

Num app real com várias rotas empilhadas, a prévia de um widget alto na árvore (`MaterialApp`, `Navigator`, a tela de uma rota) dispara no app uma falha de asserção do próprio framework: `'debugAlsoPaintedParent || childLayer.attached': is not true` (`rendering/object.dart:155`). Isso acontece porque o framework redesenha a partir do repaint boundary acima do widget e encontra a camada de uma rota que não está na tela. O framework captura o erro e o app segue, mas o console de debug do VS Code se enche de erros a cada seleção.

Os parâmetros do `screenshot` não evitam essa falha, e de fora do app o Flask não sabe quais widgets a disparam.

## 2. Objetivo

O Flask só pede a prévia de um widget quando o usuário a pede. Selecionar widgets na árvore deixa de gerar erros no console do app.

## 3. Fora de escopo

- Evitar a falha do framework quando o usuário pede a prévia de um widget que a dispara.
- Qualquer outra mudança na SPEC-0009: árvore, detalhes, layout, modo de seleção e grupos de objetos ficam como estão.
- Lembrar a escolha entre seleções ou entre sessões.

## 4. Termos novos

Nenhum.

## 5. Modelo de domínio

Sem mudança. `WidgetPreview` continua sendo o PNG do widget selecionado.

## 6. Casos de uso

Substitui uma linha e acrescenta outra à tabela da SPEC-0009, seção 6:

| Caso | Gatilho | Efeito |
|---|---|---|
| Selecionar widget na árvore | Usuário | `WidgetSelected`; avisa o framework da seleção; carrega detalhes e layout. **Não** pede a prévia |
| Mostrar a prévia | Usuário, pelo botão "Mostrar prévia" | Chama `ext.flutter.inspector.screenshot` para o widget selecionado e mostra o PNG |

Trocar a seleção descarta a prévia anterior: o novo widget começa sem prévia. Num hot reload que mantém a seleção, a prévia só é pedida de novo se estava sendo mostrada.

## 7. Contratos externos

Sem mudança nos parâmetros. `ext.flutter.inspector.screenshot` só é chamado pelo caso "Mostrar a prévia".

## 8. Interface

No lugar da prévia, com um widget selecionado e sem prévia pedida, o painel mostra o botão "Mostrar prévia". Enquanto a prévia carrega, ele mostra um indicador de carregamento. Se o framework não devolve imagem, mostra "Prévia indisponível para este widget." O resto do painel segue a SPEC-0009.

## 9. Requisitos não funcionais

O limite da SPEC-0009 continua valendo para detalhes e layout: visíveis em menos de 300 ms depois da seleção.

## 10. Critérios de aceite

- **CA-01** — Dada uma sessão em debug, quando o usuário seleciona um widget na árvore, então `ext.flutter.inspector.screenshot` não é chamado.
- **CA-02** — Dado um widget selecionado, quando o usuário pede a prévia, então `ext.flutter.inspector.screenshot` é chamado com o `valueId` dele e o PNG é mostrado.
- **CA-03** — Dada a prévia de um widget sendo mostrada, quando o usuário seleciona outro widget, então a prévia some e `screenshot` não é chamado para o novo widget.
- **CA-04** — Dada a prévia sendo mostrada, quando um hot reload mantém a seleção, então `screenshot` é chamado de novo para o widget selecionado.
- **CA-05** — Dado um widget selecionado, quando o usuário pede a prévia e o framework não devolve imagem, então o painel mostra "Prévia indisponível para este widget."
