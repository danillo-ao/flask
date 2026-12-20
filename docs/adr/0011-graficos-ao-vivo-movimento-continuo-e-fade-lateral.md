# ADR-0011 — Gráficos ao vivo: movimento contínuo e fade nas laterais

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-20 |
| Complementa | [ADR-0010](0010-artefato-de-referencia-do-front-end.md) |

## Contexto

O Flask tem gráficos que recebem dados em tempo real: o de memória ([SPEC-0006](../../specs/SPEC-0006-memory-monitor.md)) recebe uma amostra por ciclo de polling, e o de tempo por frame ([SPEC-0007](../../specs/SPEC-0007-frame-performance.md)) recebe frames que o Flutter envia em lotes. Desenhados do jeito direto, os dois "pulam": a janela salta uma amostra ou uma barra inteira a cada chegada, pontos e barras aparecem e somem na borda, e um pico novo muda a escala de uma vez. O resultado parece quebrado, mesmo com os dados certos.

## Decisão

Todo gráfico que rola com dados ao vivo segue estas regras.

### Movimento contínuo

- A janela rola a cada quadro da interface (`request_repaint`), não a cada dado novo.
- A borda direita fica um pouco atrás do dado mais novo, para ele entrar deslizando em vez de surgir.
  - Memória: a borda segue o relógio com atraso de 1,5 ciclo de polling (`CHART_LAG_MS`).
  - Frames: a borda segue o número de sequência do frame mais novo (`FrameTimeline::first_seq`), com atraso de cerca de 0,2 s. A própria velocidade é suavizada (0,3 s), para os lotes não fazerem a faixa acelerar e frear.
- A posição de cada dado vem de algo que não muda depois que ele chega: o horário da amostra, ou o número de sequência do frame. Ela nunca vem do índice na lista, que desloca tudo quando o dado mais antigo sai.
- Mudanças bruscas não deslizam: troca de sessão, "Limpar" ou um atraso maior que uma tela inteira levam o gráfico direto para o fim.

### O que se suaviza e o que não

- **Suaviza:**
  - A escala do eixo Y: 0,25 a 0,35 s.
  - O valor da ponta de uma série de linha (memória): 0,3 s.
- **Não anima:**
  - A altura e a cor das barras.
  - O destaque de hover e a seleção.

  São dados que a pessoa está lendo, atualizados dezenas de vezes por segundo, e animá-los só atrasaria a leitura.
- Valores de duração e atraso ficam como constantes nomeadas no painel, junto ao gráfico.

### Bordas

- Os dados continuam sendo desenhados numa faixa além das bordas do gráfico, que fica cortada (`CHART_EDGE_HIDDEN` na memória; no gráfico de frames, as barras novas nascem atrás da borda direita). Ninguém vê um ponto ou uma barra sendo criada ou descartada.
- Cada lateral tem um gradiente de 28 px (`CHART_FADE`) da cor do painel (`theme::SURFACE`) para transparente, desenhado sobre os dados com `theme::edge_fade`. A função mora no `shared_kernel` para todos os gráficos usarem a mesma.

### Navegação

- Rolar (roda, trackpad ou arrasto) para de acompanhar os dados novos. A vista fica parada até a pessoa voltar à ponta direita ou clicar em "Voltar ao vivo".
- Clicar num ponto seleciona o dado mais próximo e fixa a vista, para ele não escapar enquanto os detalhes são lidos.
- Enquanto o ponteiro está sobre o gráfico, a roda rola o gráfico, não a página.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Posicionar pelo índice na lista e saltar a cada dado | É o comportamento que pulava; também desloca tudo quando o histórico chega ao limite |
| Suavizar a posição sem suavizar a velocidade | Com dados em lotes (frames do Flutter), a faixa acelera e freia a cada lote |
| Animar a altura das barras ao chegar | Atrasa a leitura de um dado que muda dezenas de vezes por segundo |
| `ScrollArea` com `stick_to_right` | Não distingue rolagem da pessoa de crescimento do conteúdo e deixa a página rolar junto |
| Cortar o gráfico seco na borda, sem fade | Os dados aparecem e somem de repente nas laterais |

## Consequências

- Gráficos novos (por exemplo, os da [SPEC-0010](../../specs/SPEC-0010-enhanced-tracing-and-rebuild-stats.md)) seguem estas regras e usam `theme::edge_fade`.
- Um gráfico ao vivo redesenha a cada quadro enquanto acompanha os dados. Ele para de redesenhar quando está pausado, parado na rolagem ou já alcançou o dado mais novo.
- O `egui` não lê a preferência de movimento reduzido do sistema. Se isso mudar, a suavização da rolagem deve ser desligada nesse modo, e um ADR novo registra a regra.
