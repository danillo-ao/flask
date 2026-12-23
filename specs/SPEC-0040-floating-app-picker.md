# SPEC-0040 — Seletor flutuante de apps

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-23 |
| Depende de | SPEC-0002, SPEC-0026, SPEC-0039 |
| Altera | SPEC-0002 (seção 8), SPEC-0039 (seções 3 e 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O rodapé do menu lateral lista um cartão por app ([SPEC-0002](SPEC-0002-debug-session-attachment.md), seção 8, com a linha de baixo da [SPEC-0026](SPEC-0026-session-device-and-versions.md)). O cartão do app ativo ainda mostra os detalhes: versão do VM Service, Dart, Flutter e isolates. Cada app a mais empilha um cartão no rodapé, que cresce para cima e toma o espaço dos destinos. Até 10 sessões encerradas continuam na lista (SPEC-0002, CA-12). Com o menu recolhido ([SPEC-0039](SPEC-0039-collapsible-sidebar.md)), o rodapé mostra um ícone por app, com o mesmo problema.

O artefato de referência ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) mostra no rodapé do menu um único seletor de instância. A lista só aparece quando o usuário vai trocar de app. Esta spec adota essa ideia com um seletor flutuante no sistema visual do Flask.

A SPEC-0039 deixou a remoção de apps encerrados só no menu expandido. Com o seletor, a remoção passa a funcionar nos dois modos.

## 2. Objetivo

O rodapé do menu lateral passa a mostrar só o app ativo. Clicar nele abre um seletor flutuante, por cima do conteúdo, com todos os apps. Escolher um app troca a sessão ativa e fecha o seletor. Remover um app encerrado também passa a ser feito no seletor, com o menu expandido ou recolhido. A altura do rodapé deixa de depender do número de apps.

## 3. Fora de escopo

- Busca ou filtro dentro do seletor.
- Atalho de teclado global para abrir o seletor.
- Mudar quais apps aparecem, a ordem deles, a retenção de sessões encerradas ou a regra que escolhe a sessão ativa (SPEC-0002).
- Mudar o conteúdo do cartão do app ativo e dos detalhes (SPEC-0002, SPEC-0026).
- Mover o seletor para a barra de título ou para a barra de status.
- "Tentar de novo" numa sessão que falhou.
- Gravar se o seletor estava aberto.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Seletor de apps | `AppPicker` | Lista flutuante, aberta pelo cartão do app ativo no rodapé do menu lateral, onde o usuário escolhe a sessão ativa ou remove uma sessão encerrada. |

## 5. Modelo de domínio

Nenhuma mudança no domínio do Session. Escolher e remover usam os casos de uso "Selecionar sessão ativa" e "Remover sessão" da SPEC-0002, sem mudança.

O seletor é estado de interface, aberto ou fechado. Começa fechado sempre que o Flask abre.

Invariantes:

- O seletor só abre com pelo menos um app na lista.
- Se a lista ficar vazia com o seletor aberto, ele fecha.

Nenhum evento de domínio.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Abrir o seletor | Usuário aciona o gatilho (clique, ou Enter/Espaço com o foco nele) | O seletor abre com o foco no app ativo; sem app ativo, no primeiro da lista |
| Escolher um app | Usuário aciona um app no seletor | O app vira a sessão ativa e o seletor fecha. Escolher o app que já está ativo só fecha o seletor |
| Remover um app encerrado | Usuário aciona "Remover da lista" num app `Encerrada` | O app sai da lista (SPEC-0002) e o seletor continua aberto |
| Fechar sem escolher | Esc, clique fora do seletor ou o gatilho acionado de novo | O seletor fecha e a sessão ativa não muda. Esc devolve o foco ao gatilho; o gatilho também, se o seletor estava em uso pelo teclado. Um clique fora segue para onde foi dado (um destino do menu, o botão de recolher, um campo), e o foco fica com ele |

## 7. Contratos externos

Nenhum. Abrir, fechar e navegar no seletor não chamam o VM Service nem a bridge, e nada entra em `preferences.json`.

## 8. Interface

Altera o item "Barra lateral com a lista de sessões" da seção 8 da SPEC-0002 e o item "Apps recolhidos" da seção 8 da SPEC-0039. Também retira da seção 3 da SPEC-0039 a restrição de remover apps só com o menu expandido.

O que se mostra de cada app não muda: nome, linha de baixo da SPEC-0026, status pill, motivo da falha e, no app ativo, os detalhes. Muda só onde cada coisa aparece.

**Menu expandido**

- **Gatilho:** abaixo do título "Apps" fica um único cartão, o do app ativo, como é hoje: nome; linha de baixo com o status pill; motivo, se a sessão falhou; detalhes. Na linha do nome, à direita, fica o ícone `unfold-more` do Hugeicons ([ADR-0008](../docs/adr/0008-icones-hugeicons.md)) no lugar do botão de remover. O cartão inteiro é o gatilho. Ele entra na ordem de Tab e abre com Enter ou Espaço. A dica é "Trocar app". Para leitor de tela, o nome é "Trocar app, atual: nome · status" (por exemplo "Trocar app, atual: financee · Conectada").
- **Apps na lista, nenhum ativo** (o ativo foi removido e nenhum outro está conectado): o gatilho mostra só "Escolher app", em texto apagado, com o mesmo ícone. Sem linha de baixo e sem detalhes. Leitor de tela: "Escolher app".
- **Sem apps:** "Nenhum app conectado", como hoje, sem gatilho.
- **Seletor:** abre acima do gatilho, alinhado às bordas dele e com a mesma largura, por cima das telas. Usa a superfície elevada do tema (`RAISED`), borda de 1 pt, cantos `RADIUS_PANEL` e sombra. Uma linha por app, na ordem da lista de hoje: nome; linha de baixo com o status pill; motivo da falha em vermelho, se houver. As linhas não têm os detalhes. A linha do app ativo tem o fundo elevado e o nome em destaque, como o destino atual do menu, e o leitor de tela a lê como selecionada. Apps `Encerrada` têm o botão `trash` "Remover da lista" na linha do nome; os outros não têm.
- **Muitos apps:** se a lista não cabe entre o gatilho e o topo da janela, ela rola dentro do seletor. Ao abrir, o app ativo está visível.

**Menu recolhido**

- O rodapé mostra um único item: o ícone `smartphone` com o ponto na cor do status do app ativo, como na SPEC-0039. A dica e o nome para leitor de tela continuam "nome · status", com o motivo da falha na linha de baixo. Sem app ativo e com apps na lista, o ícone fica sem ponto e a dica é "Escolher app". Sem apps, a área fica vazia.
- Acionar o item abre o mesmo seletor, à direita do menu, com a borda de baixo alinhada à do item e 240 pt de largura. Remover funciona como no menu expandido.
- Recolher ou expandir o menu com o seletor aberto fecha o seletor.

**Teclado no seletor**

- ↑ e ↓ movem o foco entre os apps e os botões de remover; do último item, ↓ volta ao primeiro, e do primeiro, ↑ vai ao último. Tab e Shift+Tab passam pelos mesmos itens na ordem de Tab da janela.
- Enter ou Espaço aciona o item com foco. Esc fecha.
- O anel de foco das linhas aparece quando o seletor está em uso pelo teclado: aberto por Enter ou Espaço, ou depois de ↑, ↓ ou Tab. Aberto por clique, o foco já está no app ativo, mas sem anel.

**Movimento**

- O seletor abre com opacidade de 0 a 1 e escala de 0,96 a 1, a partir da borda que encosta no gatilho (de baixo no menu expandido, esquerda no recolhido). Dura `DUR_MICRO` (120 ms), com a curva `EASE_OUT`.
- Fecha sem animação.
- O ícone `unfold-more` não gira.

**Atualizações com o seletor aberto**

- Um app que conecta, falha, encerra, aparece ou some atualiza as linhas no mesmo quadro, e o seletor continua aberto. A exceção é a lista ficar vazia (seção 5).

## 9. Requisitos não funcionais

- O seletor abre no mesmo quadro do clique.
- O seletor aberto não pausa a atualização das telas atrás dele.
- O seletor nunca sai da janela, inclusive na largura mínima de 960 pt.
- Com 10 sessões encerradas mais as que estão rodando, a lista rola sem perder quadros.

## 10. Critérios de aceite

- **CA-01** — Dadas três sessões com "financee" ativa e o seletor fechado, então o rodapé do menu mostra só o cartão de "financee", e as outras duas não aparecem.
- **CA-02** — Dado o seletor fechado e pelo menos um app, quando o usuário aciona o gatilho, então o seletor abre e lista todos os apps na ordem da lista de sessões.
- **CA-03** — Dado o seletor aberto, quando o usuário aciona "app_pedidos", então "app_pedidos" vira a sessão ativa e o seletor fecha.
- **CA-04** — Dado o seletor aberto, quando o usuário pressiona Esc, clica fora dele ou aciona o gatilho de novo, então o seletor fecha e a sessão ativa não muda.
- **CA-05** — Dado o seletor aberto com dois apps `Encerrada` e um `Conectada`, então só os dois encerrados têm "Remover da lista". Quando o usuário remove um deles, então ele sai da lista e o seletor continua aberto.
- **CA-06** — Dado o seletor aberto com um único app, `Encerrada`, quando o usuário o remove, então o seletor fecha e o rodapé mostra "Nenhum app conectado".
- **CA-07** — Dados apps na lista e nenhuma sessão ativa, então o gatilho mostra "Escolher app", e acioná-lo abre o seletor.
- **CA-08** — Dada a lista de apps vazia, então o rodapé mostra "Nenhum app conectado" e não há gatilho.
- **CA-09** — Dado "financee" ativo com status `Conectada`, então o nome do gatilho para leitor de tela é "Trocar app, atual: financee · Conectada"; sem app ativo, é "Escolher app".
- **CA-10** — Dado o menu recolhido com três apps, então o rodapé tem um único item. Quando o usuário o aciona, então abre o mesmo seletor com os três apps, e remover um app encerrado funciona como no menu expandido.
- **CA-11** — Dado o seletor aberto, quando o usuário recolhe ou expande o menu, então o seletor fecha.
- **CA-12** — Dado o seletor aberto, quando um app passa de `Conectando` a `Conectada`, então a linha dele mostra "Conectada" no mesmo quadro e o seletor continua aberto.
- **CA-13** — Dado o foco no gatilho, quando o usuário pressiona Enter, então o seletor abre com o foco no app ativo. Quando pressiona ↓, então o foco vai para o próximo item do seletor.
