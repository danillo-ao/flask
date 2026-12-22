# SPEC-0023 — Tela da bridge com a saúde dos vínculos

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Bridge |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0001 |
| Altera | SPEC-0001 (seções 7.3, 7.4, 7.5 e 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Pela [SPEC-0001](SPEC-0001-ide-bridge.md), seção 8, o Flask só mostra um indicador "VS Code conectado/não conectado" na barra de status, com as pastas no hover. O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) tem uma tela "VS Code Bridge" com: projeto aberto, versão da extensão, último sinal, latência, os botões "Testar conexão", "Desconectar" e "Reiniciar bridge", o passo a passo de conexão e as sessões recentes.

Hoje não há como saber se um vínculo ainda responde nem quanto tempo ele leva, e o usuário não tem como derrubar ou refazer a bridge sem reiniciar o Flask.

Ficam de fora, de propósito, os campos de configuração do artefato que contradizem a SPEC-0001 e as invariantes do produto: host e porta editáveis (a bridge escuta só em `127.0.0.1`, em porta aleatória publicada no arquivo de descoberta), "Conectar automaticamente" e a escolha do editor.

## 2. Objetivo

Uma aba "VS Code Bridge" lista cada janela vinculada com as pastas do workspace, o nome e a versão do IDE, a versão da extensão, há quanto tempo veio o último sinal e a latência medida. O Flask mede a latência sozinho a cada 5 s, e o usuário pode testar na hora, desconectar uma janela ou reiniciar a bridge inteira (token e porta novos). A tela também mostra as sessões do IDE vistas desde que o Flask abriu.

## 3. Fora de escopo

- Editar host, porta ou token.
- Persistir o histórico de sessões entre execuções do Flask.
- Escolher o editor que abre arquivos (o vínculo dono da sessão continua sendo o usado).
- Ações do editor ligáveis e desligáveis listadas no artefato.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Sinal do vínculo | `LinkHeartbeat` | Resposta da extensão a um `bridge.ping`, com o horário de chegada e a latência de ida e volta. |
| Sessão recente | `RecentIdeSession` | Sessão do IDE já encerrada nesta execução do Flask, com nome, pasta, início e fim. |

## 5. Modelo de domínio

**Agregado `IdeLink`** (SPEC-0001) ganha:

- `extensionVersion?` (de `bridge.hello`), `lastHeartbeat?: LinkHeartbeat`, `closedByUser: bool`.
- Invariantes:
  - `lastHeartbeat` só avança: um pong com horário anterior ao atual é ignorado.
  - Um link `connected` sem pong há mais de 15 s passa a `unresponsive`; volta a `connected` no próximo pong. `unresponsive` não encerra as sessões do link.
  - Um link fechado pelo usuário tem `closedByUser = true` e vai para `closed` como na SPEC-0001.
- Eventos novos: `LinkHeartbeatReceived(linkId, latencyMs)`, `LinkUnresponsive(linkId)`, `BridgeRestarted`.

**Coleção `RecentIdeSessions`**: no máximo 20, da mais recente para a mais antiga. Cada `IdeSessionEnded` acrescenta uma.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Medir sinal | Timer de 5 s por link `connected` ou `unresponsive` | `bridge.ping`; no pong, `LinkHeartbeatReceived` |
| Testar conexão | Usuário clica "Testar conexão" | `bridge.ping` imediato em todos os links; resultado visível em até 2 s |
| Detectar silêncio | Sem pong há 15 s | `LinkUnresponsive` |
| Desconectar janela | Usuário clica "Desconectar" num link | Fecha o WebSocket com código `4000`; o link vai para `closed` |
| Reiniciar bridge | Usuário clica "Reiniciar bridge" e confirma | Fecha todos os links, gera token e porta novos, regrava `bridge.json`; `BridgeRestarted` |
| Registrar sessão recente | `IdeSessionEnded` | Acrescenta em `RecentIdeSessions` |

## 7. Contratos externos

Acréscimos à SPEC-0001:

**7.3 (extensão → Flask):** `bridge.hello` ganha o parâmetro opcional `extensionVersion: string`. A ausência não é erro.

**7.4 (Flask → extensão):**

| Método | Tipo | Parâmetros | Resposta |
|---|---|---|---|
| `bridge.ping` | requisição | `sentAt: int` (micros do relógio do Flask) | `{ sentAt }` ecoado |

A latência é `agora − sentAt` medida no Flask. Um ping sem resposta em 5 s conta como perdido.

**7.5 (extensão):** ao receber o fechamento com código `4000`, a extensão **não** tenta reconectar pelo backoff. Ela volta a conectar quando o `bridge.json` muda ou quando o usuário clica no item da barra de status. Qualquer outro código de fechamento segue a reconexão da SPEC-0001.

Reiniciar a bridge usa os mesmos passos de "Publicar descoberta" da SPEC-0001: o arquivo continua com permissão `0600` e a porta continua em `127.0.0.1`. As extensões reconectam pela observação do arquivo.

## 8. Interface

Nova entrada "VS Code Bridge" na navegação. O indicador da barra de status da SPEC-0001 continua e passa a mostrar a latência do link da sessão ativa ("Latência 4 ms").

- Um cartão por link: estado (conectado, sem resposta), pastas do workspace, "VS Code 1.x · extensão 0.x", "Último sinal há N s", latência e o botão "Desconectar".
- Barra superior: "Testar conexão" e "Reiniciar bridge" (este pede confirmação: "As janelas do VS Code vão reconectar sozinhas e as ferramentas recomeçam a coleta.").
- Painel "Como conectar" com os passos já usados no estado vazio da SPEC-0001.
- Linha "Sessões recentes": nome e horário de início de cada uma.

Estados: nenhum link (estado vazio da SPEC-0001 com o passo a passo), link sem resposta (cartão em amarelo com "sem resposta há N s"), extensão antiga sem `extensionVersion` ("versão da extensão desconhecida").

## 9. Requisitos não funcionais

- O ping não pode atrasar outras mensagens: ele vai pelo mesmo WebSocket, sem fila própria.
- Reiniciar a bridge termina em menos de 1 s. Como na SPEC-0001, fechar um link encerra as sessões dele; quando a extensão reconecta, o Flask as recupera por `ide.listSessions` e as anexa de novo (SPEC-0002). A confirmação avisa disso.
- O token novo nunca aparece em logs nem na interface.

## 10. Critérios de aceite

- **CA-01** — Dado um link conectado, quando passam 5 s, então o Flask envia `bridge.ping` e, com o pong, a latência e o último sinal são atualizados.
- **CA-02** — Dado um link que não responde a pings por 15 s, então ele passa a `unresponsive` e as sessões dele continuam.
- **CA-03** — Dado um link `unresponsive`, quando um pong chega, então ele volta a `connected`.
- **CA-04** — Dado um pong com `sentAt` anterior ao do último sinal, então o último sinal não muda.
- **CA-05** — Dado "Testar conexão", então todos os links recebem `bridge.ping` imediatamente.
- **CA-06** — Dado "Desconectar" num link, então o WebSocket fecha com código `4000` e o link vai para `closed`.
- **CA-07** — Dada a extensão fechada com código `4000`, então ela não reconecta pelo backoff; quando o `bridge.json` muda, ela reconecta.
- **CA-08** — Dado "Reiniciar bridge" confirmado, então `bridge.json` tem porta e token diferentes, permissão `0600`, e a porta aceita conexões só em `127.0.0.1`.
- **CA-09** — Dado `bridge.hello` sem `extensionVersion`, então o link conecta e mostra "versão da extensão desconhecida".
- **CA-10** — Dadas 21 sessões encerradas, então `RecentIdeSessions` tem 20 e a mais antiga saiu.
- **CA-11** — Dada uma sessão do IDE em andamento, quando a bridge é reiniciada e a extensão reconecta, então o Flask chama `ide.listSessions` e a sessão volta a aparecer com a mesma URI do VM Service.
