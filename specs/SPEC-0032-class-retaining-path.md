# SPEC-0032 — Caminho de retenção de uma instância por classe

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Memory |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0006 |
| Altera | SPEC-0006 (seções 3 e 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A tabela de alocações por classe da [SPEC-0006](SPEC-0006-memory-monitor.md) mostra quantas instâncias e quantos bytes cada classe tem, mas não por que elas continuam vivas. A SPEC-0006 deixa "caminhos de retenção" fora de escopo junto com o heap snapshot, que segue proibido (`requestHeapSnapshot`, SPEC-0002). O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) tem a coluna "Retidas por" (por exemplo `Uint8List` retida por `ImageCache`).

O VM Service tem um caminho que não exige snapshot: `getInstances` devolve instâncias vivas de uma classe e `getRetainingPath` devolve a cadeia de referências de uma instância até uma raiz de GC. Esta spec usa esse caminho, sob demanda e para uma instância de amostra.

## 2. Objetivo

Na tabela de alocações, o usuário pede "Ver retenção" numa classe. O Flask pega uma instância viva dessa classe, busca o caminho de retenção dela e mostra a cadeia do objeto até a raiz, com o campo ou índice que segura cada elo. A coluna "Retida por" passa a mostrar o primeiro dono no caminho das classes já consultadas.

## 3. Fora de escopo

- Heap snapshot e `requestHeapSnapshot` (continuam proibidos).
- Agregar caminhos de todas as instâncias de uma classe ou detectar leaks automaticamente.
- Consultar retenção de todas as classes de uma vez.
- Escolher qual instância usar como amostra.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Caminho de retenção | `RetainingPath` | Cadeia de referências de um objeto até uma raiz de GC, com o campo, índice ou chave de cada elo. |
| Primeiro dono | `firstRetainer` | Primeiro objeto do caminho de retenção, depois do próprio alvo, cuja classe não é interna da VM (`_List`, `_Map`, `_Set`, `_Closure`, `Context`). |

## 5. Modelo de domínio

**Value object `RetainingPath`**: `classRef`, `elements: [(className, library, parentField?, parentListIndex?, parentMapKey?)]`, `gcRootType`, `truncated: bool`.

- Invariantes: `elements[0]` é a instância alvo; `truncated` é verdadeiro quando o `length` informado é maior que os elementos devolvidos.
- `firstRetainer` é calculado a partir de `elements[1..]` com a regra do glossário; sem candidato, é o próprio `gcRootType`.

**Agregado `AllocationSnapshot`** (SPEC-0006) ganha `retention: Map<classId, RetentionState>`, com `RetentionState` ∈ {`loading`, `found(path)`, `noInstances`, `failed(reason)`}.

- Invariante: a retenção pertence ao perfil em que foi pedida; um perfil novo começa sem retenções.
- Evento: `RetainingPathResolved(sessionId, classId, path)`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Ver retenção | Usuário clica "Ver retenção" numa classe | `getInstances` com limite 1; com instância, `getRetainingPath`; guarda o resultado |
| Abrir no editor | Usuário clica num elo cuja classe tem localização | `SourceLocationRequested` com a localização da classe |

## 7. Contratos externos

| Chamada | Uso |
|---|---|
| `getInstances(isolateId, objectId: classRef.id, limit: 1)` | `totalCount` e `instances[0]` |
| `getRetainingPath(isolateId, targetId: instances[0].id, limit: 16)` | `length`, `gcRootType`, `elements[].value` (classe), `parentField`, `parentListIndex`, `parentMapKey` |
| `getObject(isolateId, classId)` | `location` da classe, só ao abrir no editor |

`totalCount = 0` resulta em `noInstances`. Os ids de objeto devolvidos não são guardados depois de montar o `RetainingPath`. Timeout de cada chamada: 10 s.

## 8. Interface

- Tabela de alocações: coluna "Retida por" com o `firstRetainer` das classes consultadas e o botão "Ver retenção" nas demais.
- Painel "Retenção · <Classe>" abaixo da tabela: lista vertical do alvo até a raiz, um elo por linha ("ImageCache._cache[key]"), a raiz no fim ("raiz: <gcRootType>"), e "caminho cortado em 16 elos" quando `truncated`.

Estados: carregando ("Buscando uma instância…"), sem instâncias vivas ("Nenhuma instância viva agora; capture um perfil novo."), falha (mensagem com "Tentar de novo"), com dados.

## 9. Requisitos não funcionais

- Uma consulta por clique; nenhuma consulta automática ao capturar o perfil.
- Do clique ao caminho visível: p95 abaixo de 1 s com o app em simulador local.

## 10. Critérios de aceite

- **CA-01** — Dado "Ver retenção" numa classe, então `getInstances` é chamado com `limit: 1` e depois `getRetainingPath` com o id da instância e `limit: 16`.
- **CA-02** — Dado `totalCount = 0`, então o estado é `noInstances` e `getRetainingPath` não é chamado.
- **CA-03** — Dados os elos `Uint8List` → `_List` → `ImageCache`, então o primeiro dono é `ImageCache`.
- **CA-04** — Dado `length: 30` com 16 elementos devolvidos, então `truncated` é verdadeiro e a interface avisa.
- **CA-05** — Dado um elo com `parentMapKey`, então a linha mostra o campo seguido da chave entre colchetes.
- **CA-06** — Dado um perfil novo capturado, então as retenções do anterior não aparecem.
- **CA-07** — Dado um ciclo completo de uso da tela, então `requestHeapSnapshot` nunca é chamado.
