# SPEC-0021 — Uso de CPU contínuo do isolate principal

| Campo | Valor |
|---|---|
| Status | Proposta |
| Contexto | CPU Profiler |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0005 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)), tela "CPU e memória", mostra um gráfico contínuo de uso de CPU dos últimos 60 s, o valor atual em porcentagem e o pico com horário. A [SPEC-0005](SPEC-0005-cpu-profiler.md) só cobre gravações marcadas pelo usuário (iniciar e parar), analisadas depois. Não existe hoje um indicador contínuo de quanto o isolate principal está ocupado.

O VM Service não expõe a porcentagem de CPU do processo. O que ele expõe são as amostras do profiler: o sampler da VM só amostra uma thread enquanto ela está dentro do isolate executando código. A quantidade de amostras num intervalo, dividida pela quantidade máxima possível no mesmo intervalo, é a fração do tempo em que o isolate esteve ocupado.

## 2. Objetivo

Para a sessão ativa, o Flask mostra continuamente a ocupação do isolate principal em porcentagem, num gráfico dos últimos 60 s com amostras a cada 1 s, o valor do último segundo e o pico da janela com o horário. Isso funciona sem o usuário iniciar uma gravação de CPU.

## 3. Fora de escopo

- CPU do processo inteiro, das threads de raster e de I/O do engine, ou de outros isolates.
- Atribuir o pico a uma função ou widget (isso continua sendo a gravação da SPEC-0005).
- Mudar o período de amostragem escolhido pelo usuário na SPEC-0005.
- Janelas maiores que 60 s.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Ocupação do isolate | `IsolateLoad` | Fração, de 0 a 100 %, de um intervalo em que o isolate principal esteve executando, estimada pela contagem de amostras de CPU. |

## 5. Modelo de domínio

**Value object `IsolateLoad`**: `timestamp` (micros), `percent` (0–100), `sampleCount`.

- Invariante: `percent = min(100, sampleCount × samplingPeriod / intervalo × 100)`. Intervalo sem amostras = 0 %.

**Agregado `LoadTimeline`** (por sessão): janela circular das últimas 60 `IsolateLoad`.

- Invariantes: no máximo 60 pontos; timestamps estritamente crescentes; o pico é o ponto de maior `percent` dentro da janela (empate: o mais recente).
- Evento: `IsolateLoadSampled(sessionId, load)`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Amostrar ocupação | Timer de 1 s com sessão conectada | Pede as amostras do último intervalo, calcula `IsolateLoad`, emite `IsolateLoadSampled` |
| Limpar janela | `SessionDisconnected` | Descarta a `LoadTimeline` da sessão |

O timer não sobrepõe chamadas: o próximo ciclo só começa depois que o anterior termina. Um ciclo atrasado cobre o intervalo desde o fim do anterior.

## 7. Contratos externos

- `getCpuSamples(isolateId, timeOriginMicros, timeExtentMicros)` no isolate principal, com a origem no fim do intervalo anterior. Do resultado só são usados `sampleCount`, `samplePeriod`, `timeOriginMicros` e `timeExtentMicros`.
- `setFlag('profiler', 'true')` só é chamado se `getFlagList` mostrar o profiler desligado, como na SPEC-0005. O Flask não muda `profile_period`.

**Premissa a validar antes da aprovação:** com o isolate de UI do Flutter parado esperando mensagens, o sampler não gera amostras (a thread sai do isolate entre tarefas). Um spike com `fixtures/sample_app` ocioso e depois rolando uma lista confirma que a ocupação fica perto de 0 % e sobe durante a rolagem; se não, esta spec é rejeitada e substituída.

## 8. Interface

Na tela de CPU, acima da área de gravação, um painel "Uso de CPU · isolate principal" com o gráfico de área dos últimos 60 s, eixo de 0 a 100 %, o valor do último segundo em destaque e a linha "pico: N% às HH:MM:SS".

Estados:

- Sem sessão ou desconectada: painel vazio com o texto da sessão.
- Aguardando a primeira amostra: "Medindo…".
- Profiler indisponível (o `setFlag` falhou): "Uso de CPU indisponível: o profiler da VM está desligado."
- Com dados: gráfico, valor e pico.

## 9. Requisitos não funcionais

- Um ciclo de amostragem processa a resposta em menos de 5 ms; o conteúdo das amostras não é percorrido.
- A janela ocupa menos de 4 KiB por sessão.
- Falha de um ciclo não interrompe os seguintes; o ponto daquele segundo fica ausente no gráfico.

## 10. Critérios de aceite

- **CA-01** — Dado um intervalo de 1 s com período de amostragem de 1 000 µs e 250 amostras, quando a ocupação é calculada, então o valor é 25 %.
- **CA-02** — Dado um intervalo sem amostras, quando a ocupação é calculada, então o valor é 0 %.
- **CA-03** — Dado um cálculo que daria mais de 100 %, então o valor é 100 %.
- **CA-04** — Dada uma janela com 60 pontos, quando chega o 61º, então o mais antigo sai e a janela continua com 60.
- **CA-05** — Dados dois pontos com o mesmo maior valor, então o pico informado é o mais recente.
- **CA-06** — Dada uma sessão conectada, quando passam 3 ciclos, então `getCpuSamples` foi chamado 3 vezes, cada um começando no fim do intervalo anterior, sem chamadas sobrepostas.
- **CA-07** — Dado um ciclo cujo `getCpuSamples` falha, então nenhum ponto é acrescentado e o ciclo seguinte acontece normalmente.
- **CA-08** — Dada uma sessão encerrada, então nenhum `getCpuSamples` é chamado depois de `SessionDisconnected` e a janela é descartada.
- **CA-09** — Dado um ciclo completo de amostragem, então o Flask não chama `setFlag` para `profile_period`.
