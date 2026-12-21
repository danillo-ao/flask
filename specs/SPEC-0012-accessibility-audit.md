# SPEC-0012 — Auditoria de acessibilidade pela árvore de semântica

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Accessibility |
| Criada em | 2026-12-19 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Leitores de tela (VoiceOver, TalkBack) enxergam o app pela árvore de semântica, não pelos widgets. Problemas comuns, como botão sem rótulo ou alvo de toque pequeno demais, só aparecem quando alguém testa com o leitor ligado. O Flutter já publica a árvore de semântica em texto por extensões de serviço em debug, e as regras de alvo mínimo e rótulo são verificáveis sobre ela.

## 2. Objetivo

Para a sessão ativa em debug, o Flask mostra a árvore de semântica da tela atual (rótulos, valores, ações, flags e tamanho de cada nó) e uma lista de problemas encontrados: alvo de toque menor que o mínimo da plataforma e elemento interativo ou imagem sem rótulo. Cada problema aponta para o nó na árvore. O usuário atualiza a análise depois de navegar no app.

## 3. Fora de escopo

- Contraste de cores (exige pixels e cores de fundo; spec própria).
- Simular leitor de tela, escala de texto ou outras configurações do sistema no app.
- Ligar um problema ao widget do código-fonte (a árvore de texto não traz local de criação).
- Modo profile (as extensões de dump não são registradas).

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Árvore de semântica | `SemanticsTree` | Hierarquia de nós de acessibilidade que o Flutter entrega às tecnologias assistivas. |
| Nó de semântica | `SemanticsNode` | Um nó da árvore: id, retângulo, rótulo, valor, dica, ações e flags. |
| Problema de acessibilidade | `A11yIssue` | Violação de uma regra de acessibilidade num nó, com regra, severidade e nó. |
| Alvo de toque mínimo | `minTapTarget` | Menor lado aceitável de um nó com ação de toque: 44 pt em iOS e macOS, 48 dp nas demais plataformas. |

## 5. Modelo de domínio

**Value object `SemanticsNode`**: `id: int`, `rect: (left, top, right, bottom)` em pixels lógicos, `label`, `value`, `hint`, `tooltip`, `actions: Set<String>`, `flags: Set<String>`, `children`. Largura e altura vêm do `rect` (transformações de escala não são aplicadas).

**Domain service `SemanticsDumpParser`**: converte o texto de `debugDumpSemanticsTree*` em `SemanticsTree`. Linhas que não reconhece são ignoradas sem falhar o parse.

**Domain service `A11yRules`**, regras sobre a árvore:

| Regra | Condição | Severidade |
|---|---|---|
| `tap-target` | `actions` contém `tap` ou `longPress`, e `min(width, height) < minTapTarget` | aviso |
| `missing-label` | (`actions` contém `tap`/`longPress` ou `flags` contém `isButton`, `isLink`, `isImage` ou `isTextField`) e `label`, `value`, `tooltip` vazios | erro |

Nós com `flags` contendo `isHidden` ou com `rect` vazio (largura ou altura 0) não são avaliados.

**Agregado `AccessibilityAudit`** (um por sessão)

- Campos: `tree?`, `issues: List<A11yIssue>`, `semanticsHandle?: ObjectRef`, `capturedAt`.
- Invariante: `issues` sempre corresponde a `tree`; nova árvore recalcula tudo.
- Eventos: `SemanticsEnabled`, `AuditCompleted`, `SemanticsReleased`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Ligar semântica | Usuário abre a tela pela primeira vez na sessão e confirma | Pede ao framework que gere semântica; guarda o handle; `SemanticsEnabled` |
| Analisar | Usuário clica "Analisar", ou logo após ligar a semântica | Lê a árvore, aplica as regras; `AuditCompleted` |
| Selecionar problema | Usuário | Destaca o nó na árvore |
| Liberar semântica | Usuário clica "Desligar semântica", ou `SessionDisconnected` | Descarta o handle; `SemanticsReleased` |

## 7. Contratos externos

Plataforma: `getVM().operatingSystem` (`ios` e `macos` → 44; demais → 48).

Ligar semântica: em `getIsolate(mainIsolate).libraries`, localizar a biblioteca `package:flutter/src/semantics/binding.dart`; `evaluate(isolateId, libraryId, 'SemanticsBinding.instance.ensureSemantics()', disableBreakpoints: true)`. O `InstanceRef` retornado é o handle.

Liberar: `invoke(isolateId, handleId, 'dispose', [], disableBreakpoints: true)`. Se o handle expirou, o erro é ignorado.

Árvore: `ext.flutter.debugDumpSemanticsTreeInTraversalOrder` → `data` (texto). Se a semântica não estiver ligada o texto informa isso e a análise mostra o estado correspondente.

A tela não pede mais nada ao app. Ligar a semântica muda o comportamento do app (gera a árvore em todo frame); por isso exige confirmação e é desfeito ao sair.

## 8. Interface

- Primeira abertura: explicação curta ("Para ler a árvore, o Flask liga a geração de semântica no app. Isso deixa cada frame um pouco mais caro até você desligar.") e botão "Ligar e analisar".
- Com dados: lista de problemas no topo (ícone por severidade, regra, rótulo ou tipo do nó, tamanho medido vs. mínimo) e árvore de semântica abaixo; clicar num problema rola e destaca o nó.
- Resumo: "N erros, M avisos em K nós", horário da análise e botão "Analisar de novo".
- Sem problemas: "Nenhum problema encontrado nesta tela."
- Erro: mensagem da chamada que falhou.
- Profile: "Auditoria de acessibilidade só funciona em modo debug."

## 9. Requisitos não funcionais

- Parse e regras sobre um dump de 3 000 nós em menos de 100 ms.
- Nenhum handle de semântica fica ativo depois de `SessionDisconnected` ou de "Desligar semântica".

## 10. Critérios de aceite

- **CA-01** — Dado o dump `SemanticsNode#1\n │ Rect.fromLTRB(0.0, 0.0, 40.0, 40.0)\n │ actions: tap\n │ flags: isButton\n │ label: "OK"`, então o parser produz o nó 1 com largura 40, altura 40, ação `tap`, flag `isButton` e rótulo `OK`.
- **CA-02** — Dado esse nó em `android`, então há um problema `tap-target` (40 < 48).
- **CA-03** — Dado o mesmo nó com retângulo 44 × 44 em `ios`, então não há problema `tap-target`.
- **CA-04** — Dado um nó com `actions: tap` sem `label`, `value` e `tooltip`, então há um problema `missing-label` de severidade erro.
- **CA-05** — Dado um nó com `flags: isHidden` e ação `tap` sem rótulo, então nenhum problema é gerado para ele.
- **CA-06** — Dado um dump com uma linha desconhecida, então o parse termina e a linha é ignorada.
- **CA-07** — Dado "Ligar e analisar", então `evaluate` é chamado na biblioteca `package:flutter/src/semantics/binding.dart` com `ensureSemantics()` e depois `debugDumpSemanticsTreeInTraversalOrder`.
- **CA-08** — Dado um handle guardado, quando a sessão desconecta ou o usuário desliga, então `invoke` com `dispose` é chamado nele uma única vez.
- **CA-09** — Dado o `sample_app` na tela com o botão de ícone sem rótulo, então "Analisar" lista um `missing-label`.
- **CA-10** — Dada uma sessão em profile, então nem `evaluate` nem a extensão de dump são chamados.
