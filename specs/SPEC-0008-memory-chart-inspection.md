# SPEC-0008 — Inspeção do gráfico de memória por hover e clique

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Memory |
| Criada em | 2026-12-19 |
| Depende de | SPEC-0006 |
| Altera | SPEC-0006 |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A [SPEC-0006](SPEC-0006-memory-monitor.md) define o gráfico de memória, mas só mostra os valores atuais (seção 8). Para entender um pico ou o efeito de um GC, o desenvolvedor precisa ler os valores de um instante passado, e hoje o gráfico não reage ao mouse.

## 2. Objetivo

Com o mouse sobre o gráfico, o Flask mostra uma linha vertical na amostra mais próxima do cursor e um tooltip com o horário e o valor de cada série naquele instante, além dos GCs próximos. Um clique fixa essa inspeção e pausa o gráfico, para o desenvolvedor ler sem que a janela continue rolando.

## 3. Fora de escopo

- Zoom ou arraste com o mouse (a janela continua sendo escolhida pelos chips 1/5/10 min).
- Selecionar um intervalo para comparar dois instantes.
- Ligar a amostra inspecionada a um perfil de alocação.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Ponto inspecionado | `inspected` | Amostra do gráfico cujos valores estão em exibição no tooltip, escolhida pelo hover ou fixada por clique. |

## 5. Modelo de domínio

Sem mudanças no domínio. A escolha da amostra é uma função pura da apresentação:

- `nearest_sample(samples, t) -> Option<&MemorySample>`: a amostra com o menor `|timestamp - t|`; em empate, a mais antiga. `None` se não há amostras.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Inspecionar instante | Usuário passa o mouse sobre a área do gráfico | Linha vertical e tooltip na amostra mais próxima do cursor |
| Fixar inspeção | Usuário clica no gráfico | Pausa o gráfico (como "Pausar" da SPEC-0006) e fixa o ponto inspecionado |
| Soltar inspeção | Usuário clica de novo no gráfico ou em "Retomar" | Remove o ponto fixado e retoma a rolagem |

## 7. Contratos externos

Nenhum. Usa só as amostras e GCs já coletados pela SPEC-0006.

## 8. Interface

- Hover: linha vertical fina na amostra mais próxima, um ponto em cada série visível e um tooltip com `HH:MM:SS`, Heap, Capacidade, Externa e RSS (ou "—" quando `rss = null`), em MB. Se houver GC até 1 s da amostra, o tooltip lista o tipo (New/Old).
- Clique: o ponto fica fixado mesmo com o mouse fora do gráfico; o botão da barra passa a "Retomar".
- Cursor fora da área do gráfico e nada fixado: sem linha e sem tooltip.
- Sem amostras: o gráfico mostra "Aguardando amostras…" e ignora hover e clique.

## 9. Requisitos não funcionais

- Encontrar a amostra mais próxima não pode custar mais que O(log n) por frame com a janela de 10 min.

## 10. Critérios de aceite

- **CA-01** — Dadas amostras em `t = 0, 1000, 2000`, quando o cursor está em `t = 1400`, então `nearest_sample` devolve a de `t = 1000`.
- **CA-02** — Dadas amostras em `t = 0, 1000`, quando o cursor está em `t = 500`, então `nearest_sample` devolve a de `t = 0`.
- **CA-03** — Dada uma lista vazia, então `nearest_sample` devolve `None`.
- **CA-04** — Dado o gráfico rolando, quando o usuário clica nele, então o gráfico fica pausado e o ponto inspecionado é o mais próximo do clique.
- **CA-05** — Dado um ponto fixado, quando o usuário clica em "Retomar", então o ponto fixado some e a rolagem volta.
