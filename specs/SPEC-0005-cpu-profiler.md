# SPEC-0005 — CPU profiler

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | CPU Profiler |
| Criada em | 2026-12-18 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Para achar código Dart lento, o desenvolvedor precisa gravar um intervalo de execução e ver onde o tempo foi gasto. O profiler por amostragem da Dart VM já coleta stacks; falta gravá-los num intervalo controlado e apresentá-los de forma navegável.

## 2. Objetivo

O usuário inicia e para uma gravação de CPU na sessão ativa. O Flask mostra o perfil do isolate principal como árvore de chamadas (top-down), bottom-up e flame chart, com tempo próprio e tempo total por função, e abre no VS Code a função selecionada.

## 3. Fora de escopo

- Perfis de código nativo do engine (C++) e de isolates que não sejam o principal.
- Exportar ou importar perfis.
- Comparar duas gravações.
- Filtrar por user tag ou por VM tag.

## 4. Termos novos

Nenhum. Usa: Amostra de CPU, Período de amostragem, Gravação de CPU, Perfil de CPU, Árvore de chamadas, Bottom-up, Tempo próprio, Tempo total.

## 5. Modelo de domínio

**Value object `SamplingPeriod`**: `low = 1000 µs`, `medium = 250 µs` (padrão), `high = 50 µs`.

**Agregado `CpuRecording`** (um por sessão)

- Estados: `idle` → `recording` → `processing` → `ready` (ou `failed`). De `ready`/`failed` volta a `recording` ao iniciar outra gravação.
- Campos: `period`, `startedAt: Micros?`, `stoppedAt: Micros?`, `profile?: CpuProfile`, `failure?`.
- Invariantes: só uma gravação por sessão por vez; `stoppedAt > startedAt`; período só muda em `idle`, `ready` ou `failed`.
- Eventos: `CpuRecordingStarted`, `CpuRecordingStopped`, `CpuProfileReady`, `CpuRecordingFailed`.

**Value object `CpuProfile`**

- `functions: List<ProfileFunction>` (nome, tipo, `resolvedUrl`, `SourceLocation?`).
- `samples: List<CpuSample>` (`timestamp`, `stack: List<int>` com índices em `functions`, **posição 0 = frame do topo**).
- `samplePeriod`, `timeOrigin`, `timeExtent`.

**Domain service `CallTreeBuilder`** (puro, sem I/O)

- `topDown(profile) → CallTree`: raiz sintética; cada amostra percorre o stack da base para o topo, criando ou incrementando nós por caminho.
- `bottomUp(profile) → BottomUpTree`: raízes são as funções no topo de cada amostra; filhos são os chamadores.
- `nó.totalTime = amostras que passam pelo nó × samplePeriod`; `nó.selfTime = amostras em que o nó é o topo × samplePeriod`.
- Recursão: no bottom-up, o tempo total de uma função conta cada amostra no máximo uma vez.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Iniciar gravação | Usuário | Aplica o período, limpa amostras antigas, marca `startedAt` |
| Parar gravação | Usuário | Marca `stoppedAt`, busca amostras, monta o perfil |
| Trocar visão | Usuário | Top-down, bottom-up ou flame chart do mesmo perfil |
| Buscar função | Usuário | Destaca nós cujo nome contém o texto |
| Abrir no editor | Usuário seleciona função com localização | Publica `SourceLocationRequested` |
| Abortar por desconexão | `SessionDisconnected` ou `MainIsolateChanged` durante `recording` | `CpuRecordingFailed` com motivo |

## 7. Contratos externos

1. `getFlagList` → se `profiler` for `false`, a ferramenta mostra "Profiler desligado neste app" e oferece o botão "Ligar profiler", que chama `setFlag('profiler', 'true')`.
2. Iniciar: `setFlag('profile_period', <µs>)`; `clearCpuSamples(isolateId)`; `startedAt = getVMTimelineMicros()`.
3. Parar: `stoppedAt = getVMTimelineMicros()`; `getCpuSamples(isolateId, startedAt, stoppedAt - startedAt)`.
4. Conversão: `CpuSamples.functions[i].function` → nome e `resolvedUrl`; localização vem de `ProfileFunction.function.location` quando presente (`script.uri`, `line`).

Gravação máxima: 5 minutos; ao atingir, para sozinha.

## 8. Interface

- Botões Gravar/Parar, seletor de período, cronômetro durante a gravação.
- Estado `processing`: indicador "Montando perfil…".
- Visões em abas: Árvore de chamadas, Bottom-up, Flame chart.
- Colunas nas árvores: função, tempo total (ms e %), tempo próprio (ms e %), arquivo.
- Flame chart: eixo X = tempo da gravação; cor estável por biblioteca (app, Flutter, Dart SDK, pacotes).
- Estado vazio após gravação sem amostras: "Nenhuma amostra. O app estava ocioso?"
- Aviso em `debug`: "Tempos em modo debug não representam produção. Use profile."

## 9. Requisitos não funcionais

- Montar árvores de 100 000 amostras em menos de 1 s, fora da thread de UI (isolate de trabalho).
- Gravar com período `high` não pode bloquear a interface do Flask.

## 10. Critérios de aceite

- **CA-01** — Dado um perfil com amostras `[A←main]`, `[A←main]`, `[B←main]` (topo à esquerda) e período 250 µs, então no top-down `main.total = 750 µs`, `main.self = 0`, `A.total = 500 µs`, `A.self = 500 µs`, `B.total = 250 µs`.
- **CA-02** — Dado o mesmo perfil, então no bottom-up as raízes são `A (500 µs)` e `B (250 µs)` e cada uma tem `main` como filho.
- **CA-03** — Dada uma amostra `[f←f←main]`, então no bottom-up o tempo total de `f` conta a amostra uma única vez.
- **CA-04** — Dado "Gravar" com período `high`, então `setFlag('profile_period', '50')` e `clearCpuSamples` são chamados antes de marcar `startedAt`.
- **CA-05** — Dado "Parar", então `getCpuSamples` é chamado com `timeOriginMicros = startedAt` e `timeExtentMicros = stoppedAt - startedAt`.
- **CA-06** — Dado o `sample_app` executando a tela de CPU pesada durante a gravação, então a função pesada aparece entre as 5 de maior tempo próprio.
- **CA-07** — Dada uma gravação em curso, quando o usuário tenta trocar o período, então o seletor está desabilitado.
- **CA-08** — Dado um hot restart durante a gravação, então a gravação vai para `failed` com motivo "isolate reiniciado".
- **CA-09** — Dada uma gravação de 5 minutos, então ela para sozinha.
- **CA-10** — Dada a flag `profiler = false`, então a ferramenta mostra "Profiler desligado neste app" e só chama `setFlag('profiler', 'true')` após o clique do usuário.
