# SPEC-0006 — Monitor de memória

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Memory |
| Criada em | 2026-12-18 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Vazamentos e picos de memória em Flutter costumam aparecer como crescimento contínuo do heap ou de memória externa (imagens). O desenvolvedor precisa ver essa curva em tempo real, saber quando o GC rodou e quais classes estão crescendo.

## 2. Objetivo

Para a sessão ativa, o Flask mostra um gráfico contínuo de uso de heap, capacidade de heap, memória externa e RSS, marca os eventos de GC, e permite capturar perfis de alocação por classe e comparar dois deles.

## 3. Fora de escopo

- Heap snapshot, caminhos de retenção e detecção automática de leaks (spec futura; `requestHeapSnapshot` continua proibido).
- Rastreamento de alocações com stack trace (`setTraceClassAllocation`).
- Memória nativa do engine além do RSS total.
- Isolates além do principal.

## 4. Termos novos

Nenhum. Usa: Uso de heap, Capacidade de heap, Memória externa, RSS, Amostra de memória, Evento de GC, Perfil de alocação.

## 5. Modelo de domínio

**Value object `MemorySample`**: `timestamp`, `heapUsage`, `heapCapacity`, `externalUsage`, `rss?` (bytes).

**Value object `GcEvent`**: `timestamp`, `space` ∈ {`new`, `old`}, `reason?`.

**Agregado `MemoryTimeline`** (um por sessão)

- Janela de retenção: últimos **10 minutos** de amostras e eventos de GC; o que é mais antigo sai.
- Invariante: amostras em ordem crescente de `timestamp`; amostra com `timestamp` menor ou igual à última é descartada.
- Eventos: `MemorySampled`, `GcObserved`.

**Agregado `AllocationSnapshot`**

- Campos: `id`, `takenAt`, `gcBefore: bool`, `classes: List<ClassStats>` (`className`, `libraryUri`, `instances`, `bytes`).
- Até **10** snapshots por sessão; o mais antigo sai.

**Domain service `AllocationDiff`**: dado `A` (anterior) e `B` (posterior), retorna por classe `Δinstances = B - A` e `Δbytes = B - A`; classe só em `B` conta `A = 0`; classe só em `A` conta `B = 0`. Ordenação padrão por `Δbytes` decrescente.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Amostrar memória | Timer de 1 s enquanto a sessão está conectada | `MemorySampled` |
| Observar GC | Stream `GC` | `GcObserved` |
| Forçar GC | Usuário | GC completo no app, nova amostra imediata |
| Capturar perfil de alocação | Usuário, com opção "forçar GC antes" (ligada por padrão) | Novo `AllocationSnapshot` |
| Comparar perfis | Usuário escolhe dois snapshots | Tabela de `AllocationDiff` |
| Pausar gráfico | Usuário | Para de rolar a visualização; amostragem continua |

## 7. Contratos externos

| Chamada | Uso |
|---|---|
| `getMemoryUsage(isolateId)` | `heapUsage`, `heapCapacity`, `externalUsage` |
| `getProcessMemoryUsage()` | `root.size` como RSS; se a chamada falhar, `rss = null` e a série some do gráfico |
| `streamListen('GC')` | Eventos de GC |
| `getAllocationProfile(isolateId, gc: true/false)` | Perfil de alocação; `members[].classRef`, `instancesCurrent`, `bytesCurrent` |
| `getAllocationProfile(isolateId, gc: true)` | Também usado em "Forçar GC" |

O polling de 1 s não sobrepõe chamadas.

## 8. Interface

- Gráfico de área com as 4 séries, eixo Y em MB, eixo X com os últimos 60 s por padrão (zoom até 10 min). Marcadores verticais nos GCs.
- Valores atuais acima do gráfico.
- Botões: Forçar GC, Capturar perfil, Pausar/Retomar gráfico.
- Lista de snapshots; tabela de classes com busca por nome; modo comparação com colunas Δ.
- Estado vazio da tabela: "Capture um perfil de alocação para ver as classes."

## 9. Requisitos não funcionais

- 10 minutos de amostras a 1 Hz ocupam menos de 1 MB no Flask.
- O gráfico redesenha a 60 fps com a janela de 10 min.

## 10. Critérios de aceite

- **CA-01** — Dada uma sessão conectada, então a cada 1 s há uma nova `MemorySample` com os três campos de heap preenchidos.
- **CA-02** — Dada uma amostra com `timestamp` igual à anterior, então ela é descartada.
- **CA-03** — Dadas amostras por 11 minutos, então só restam as dos últimos 10.
- **CA-04** — Dado `getProcessMemoryUsage` com erro, então as amostras têm `rss = null` e as demais séries continuam.
- **CA-05** — Dado "Forçar GC", então `getAllocationProfile(gc: true)` é chamado e um `GcEvent` aparece no gráfico.
- **CA-06** — Dados `A = {Foo: 10 inst / 100 B}` e `B = {Foo: 15 / 150, Bar: 2 / 40}`, então o diff dá `Foo: +5 / +50` e `Bar: +2 / +40`, ordenado `Foo`, `Bar`.
- **CA-07** — Dado `A = {Baz: 3 / 30}` e `B = {}`, então o diff dá `Baz: -3 / -30`.
- **CA-08** — Dado o `sample_app` na tela que aloca uma lista crescente, quando dois perfis são capturados com 5 s de intervalo, então a classe alocada aparece com `Δinstances > 0`.
- **CA-09** — Dados 11 snapshots, então restam os 10 mais recentes.
- **CA-10** — Dado um ciclo completo de uso da ferramenta, então `requestHeapSnapshot` nunca é chamado.
