# SPEC-0039 — Recolher o menu lateral até os ícones

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-23 |
| Depende de | SPEC-0002, SPEC-0035 |
| Altera | SPEC-0002 (seção 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O menu lateral ocupa 224 pt fixos: a linha da marca, os destinos de navegação e a lista de apps da [SPEC-0002](SPEC-0002-debug-session-attachment.md) (seção 8). Nas telas mais densas (Requisições com detalhes à direita, Performance, Flutter Inspector) essa largura faz falta. Quem já sabe onde fica cada ferramenta não precisa dos rótulos o tempo todo.

O artefato de referência ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) não tem o menu recolhido. Esta spec segue o mesmo sistema visual, e a divergência fica registrada no PR que a implementar.

## 2. Objetivo

Um botão na ponta direita da linha da marca recolhe o menu lateral para uma faixa estreita que mostra só os ícones dos destinos e um ícone por app. No menu recolhido, o mesmo botão expande de volta. A largura anima entre os dois modos e a área de conteúdo ganha o espaço liberado. A escolha continua valendo nas próximas vezes que o Flask abrir.

## 3. Fora de escopo

- Atalho de teclado para recolher ou expandir.
- Recolher sozinho conforme a largura da janela.
- Redimensionar o menu arrastando a borda.
- Abrir o menu expandido por cima do conteúdo ao passar o mouse.
- Remover um app encerrado da lista com o menu recolhido: continua só no modo expandido.
- Mudar a ordem, os grupos, os rótulos ou os ícones dos destinos.
- Seguir a opção "Reduzir movimento" do macOS: o `egui` não a expõe, e ela vale para todas as animações do Flask (spec futura).

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Modo do menu lateral | `SidebarMode` | Se o menu lateral mostra rótulos e cartões dos apps (`Expanded`) ou só ícones (`Collapsed`). |

## 5. Modelo de domínio

Nenhuma mudança no domínio do Session. `SidebarMode` é uma preferência de interface com dois valores, `Expanded` e `Collapsed`.

Invariante: sem preferência gravada, ou com valor que o Flask não reconhece, vale `Expanded`.

Nenhum evento de domínio.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Recolher o menu | Usuário aciona "Recolher menu" (clique, ou Enter/Espaço com o foco no botão) | O menu anima até a largura recolhida e a escolha é gravada |
| Expandir o menu | Usuário aciona "Expandir menu" | O menu anima até a largura expandida e a escolha é gravada |
| Abrir o Flask | Inicialização | Lê a escolha gravada e abre já nessa largura, sem animar; sem escolha, abre expandido |

## 7. Contratos externos

Só o sistema de arquivos local, no mesmo arquivo da [SPEC-0034](SPEC-0034-network-detail-placement.md):

- Arquivo `~/Library/Application Support/Flask/preferences.json`. A escolha fica em `{"sidebar": {"mode": "expanded" | "collapsed"}}`.
- A gravação escreve num arquivo temporário e renomeia. Os outros campos do arquivo são preservados.
- Arquivo ausente, ilegível, com JSON inválido ou com valor desconhecido vale `"expanded"`, sem mensagem.
- Nenhum dado do app inspecionado entra no arquivo.

## 8. Interface

Altera o item "Barra lateral com a lista de sessões" da seção 8 da SPEC-0002. No modo expandido nada muda, exceto o botão novo.

- **Botão:** só de ícone, na ponta direita da linha da marca (a linha com "flask debug tool", da altura da barra de título). A seta do ícone aponta para onde o menu vai. Expandido: ícone `panel-left-open` do Hugeicons ([ADR-0008](../docs/adr/0008-icones-hugeicons.md)), com a seta para a esquerda, dica e nome para leitor de tela "Recolher menu". Recolhido: ícone `panel-left-close`, com a seta para a direita, "Expandir menu". Entra na ordem de Tab e é acionado por Enter ou Espaço.
- **Larguras:** expandido, 224 pt, como hoje. Recolhido, 56 pt.
- **Linha da marca recolhida:** só o botão, centralizado. O ícone do app e o texto "flask debug tool" saem.
- **Destinos recolhidos:** cada destino vira um item só com o ícone, centralizado, na mesma ordem e altura. O destino atual mantém o fundo elevado, o ícone âmbar e a barra âmbar na borda esquerda. Passar o mouse mostra o rótulo como dica, e o leitor de tela lê o mesmo nome do modo expandido. Os separadores entre grupos continuam.
- **Ponto da aba Sobre ([SPEC-0035](SPEC-0035-about-and-self-update.md)):** com o menu recolhido, o ponto âmbar fica no canto superior direito do ícone, e a dica passa a "Sobre, versão nova instalada".
- **Apps recolhidos:** o título "Apps" sai. Cada app vira um item com o ícone `smartphone` e, no canto inferior direito dele, um ponto na cor do status pill (azul `Conectando`, verde `Conectada`, vermelho `Falhou`, cinza `Encerrada`). O app ativo fica elevado como o destino atual. A dica e o nome para leitor de tela são "nome · status" e, se a sessão falhou, o motivo numa segunda linha. Clicar seleciona o app, como o cartão expandido. Sem apps, a área fica vazia.
- **Animação:** a largura muda em 200 ms com a curva de saída do tema (`EASE_OUT`). Os ícones dos destinos ficam parados. Rótulos e cartões mantêm o layout expandido e são cobertos pela borda que se move, sem quebrar linha nem encolher. O botão acompanha a borda direita e fica visível o tempo todo. A forma recolhida dos apps só aparece com a largura recolhida; ao expandir, os cartões voltam assim que a animação começa. Um novo clique no meio da animação inverte o sentido a partir da largura atual.
- A barra de título, a barra de status e as telas não mudam; só ganham a largura liberada.

## 9. Requisitos não funcionais

- O clique muda o modo no mesmo quadro; a animação termina em 200 ms.
- Falha ao gravar a preferência não impede a troca; a escolha só não sobrevive ao fechar o Flask.
- Ler a preferência não atrasa a abertura: o arquivo tem poucos bytes e é lido uma vez.
- A largura mínima da janela (960 pt) continua valendo nos dois modos.

## 10. Critérios de aceite

- **CA-01** — Dado nenhum `preferences.json`, quando o Flask abre, então o modo do menu é `Expanded`.
- **CA-02** — Dado `preferences.json` com `{"sidebar": {"mode": "collapsed"}}`, quando o Flask abre, então o modo é `Collapsed` e a largura do menu no primeiro quadro já é 56 pt.
- **CA-03** — Dado `preferences.json` com JSON inválido ou com `"mode": "hidden"`, quando o Flask abre, então o modo é `Expanded`.
- **CA-04** — Dado `preferences.json` com `{"network": {"detail_placement": "right"}}`, quando o usuário recolhe o menu, então o arquivo passa a ter `"collapsed"` em `sidebar.mode` e `network.detail_placement` continua `"right"`.
- **CA-05** — Dada uma falha ao gravar `preferences.json`, quando o usuário recolhe o menu, então o modo passa a `Collapsed` mesmo assim.
- **CA-06** — Dado o progresso da animação `p` (0 expandido, 1 recolhido), então a largura do menu é 224 pt em `p = 0`, 56 pt em `p = 1` e 140 pt em `p = 0,5`, e a forma recolhida dos apps só é usada em `p = 1`.
- **CA-07** — Dado o modo `Expanded`, então o botão se chama "Recolher menu"; dado `Collapsed`, "Expandir menu".
- **CA-08** — Dado um app "financee" com status `Conectada`, então a dica do item recolhido é "financee · Conectada"; dado o mesmo app com status `Falhou` e motivo "VM Service recusou a conexão", então a dica é "financee · Falhou" seguida do motivo na linha de baixo.
- **CA-09** — Dado o menu recolhido e uma atualização pronta para reiniciar, então a dica do item "Sobre" é "Sobre, versão nova instalada"; sem atualização pronta, é "Sobre".
