# SPEC-0035 — Aba Sobre e atualização automática

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Update |
| Criada em | 2026-12-22 |
| Depende de | — |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O Flask não mostra a própria versão nem diz o que é, e não tem como se atualizar: para pegar uma versão nova o usuário precisa achar a release no GitHub, baixar o `.dmg` e arrastar o app para Aplicações. O mecanismo de atualização está decidido no [ADR-0013](../docs/adr/0013-atualizacao-pelas-releases-do-github.md): release mais recente do repositório `danillo-ao/flask` (público), ferramentas do macOS, SHA-256 e Team ID verificados, troca do bundle no lugar.

## 2. Objetivo

Uma aba "Sobre" mostra o nome do Flask, a versão em execução e uma descrição curta do app, com o botão "Buscar atualizações". O Flask também busca sozinho uma vez a cada abertura. Quando existe uma versão publicada mais nova, ele baixa, verifica e instala essa versão sem nenhum passo manual, e mostra "Reiniciar agora". Sessões de debug em andamento não são interrompidas: a versão nova vale quando o usuário reinicia ou na próxima abertura.

## 3. Fora de escopo

- Atualizar a extensão do VS Code.
- Canais de pré-release ou beta, e voltar para uma versão anterior.
- Pular uma versão, adiar ou desligar a busca ao abrir.
- Buscar de novo periodicamente enquanto o Flask fica aberto.
- Notas da versão, progresso em porcentagem e cancelamento do download.
- Pedir senha de administrador para instalar num diretório sem permissão de escrita.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Versão do Flask | `AppVersion` | Versão `MAJOR.MINOR.PATCH` do Flask, igual à do `Cargo.toml` (`CARGO_PKG_VERSION`) e à tag `v<versão>` da release. |
| Release publicada | `PublishedRelease` | A release mais recente do repositório do Flask no GitHub: versão, URL do `Flask-<versão>.dmg` e o SHA-256 desse anexo. |
| Atualização | `Update` | Estado da busca e da instalação de uma versão nova durante uma execução do Flask. |

## 5. Modelo de domínio

**`AppVersion`** (value object): três inteiros sem sinal. Lê `"0.2.0"` e `"v0.2.0"`; qualquer outra forma (pré-release, `0.2`, texto) não é versão. A ordem é numérica, campo a campo.

**`Update`** (agregado, um por execução). Estados:

| Estado | Significado |
|---|---|
| `Unavailable(motivo)` | O Flask não está num lugar onde possa se trocar. Terminal. |
| `Idle` | Nenhuma busca nesta execução. |
| `Checking` | Consultando a release publicada. |
| `UpToDate { checked_at }` | A release publicada não é mais nova que a versão em execução. |
| `Installing { version }` | Baixando, verificando e trocando o bundle. |
| `ReadyToRestart { version }` | A versão nova está instalada no lugar do bundle atual. Terminal. |
| `Failed { reason, at }` | A última busca ou instalação falhou. |

Invariantes:

- Só existe uma busca ou instalação por vez: pedir uma busca em `Checking` ou `Installing` não faz nada.
- Em `Unavailable` e `ReadyToRestart` nenhuma busca sai mais nesta execução.
- Só se instala uma versão **estritamente maior** que a versão em execução.
- O bundle novo só substitui o atual depois de passar nas duas verificações do ADR-0013:
  - o SHA-256 do `.dmg` é igual ao `digest` publicado;
  - regra de assinatura (`signature_matches`): se o bundle atual tem Team ID, o novo tem o mesmo Team ID e assinatura válida; se o atual não tem, qualquer um serve.
- Em qualquer falha, o bundle atual continua no lugar e intacto, e os arquivos temporários e o volume montado são removidos.

Nenhum evento é publicado para outros contextos. Para o aviso de reinício, a aba lê a contagem de sessões conectadas pelo `public.rs` do contexto Session.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Localizar o bundle | Abertura do Flask | Resolve o `Flask.app` a partir do executável atual (`<bundle>.app/Contents/MacOS/flask`). Se não está num `.app`, se o caminho passa por `AppTranslocation` ou se o diretório do bundle não aceita escrita do usuário, o estado vira `Unavailable` com o motivo. |
| Buscar ao abrir | Abertura do Flask, se não `Unavailable` | Mesmo efeito de "Buscar atualizações", sem ação do usuário. Uma falha nessa busca aparece só na aba Sobre. |
| Buscar atualizações | Botão "Buscar atualizações" | `Checking`. Se a release publicada é mais nova, segue para Instalar; senão, `UpToDate`. |
| Instalar | Busca encontrou versão mais nova | `Installing`: baixa o `.dmg`, confere o SHA-256, monta o volume, confere a assinatura, copia o bundle para o diretório do atual, troca por renomeação, desmonta e limpa. Termina em `ReadyToRestart` ou `Failed`. |
| Reiniciar | Botão "Reiniciar agora" | Agenda a abertura do bundle para depois que o processo atual terminar e encerra o Flask. |

## 7. Contratos externos

Porta `ReleaseFeed` (application) → `GithubReleaseFeed` (infrastructure):

- `GET https://api.github.com/repos/danillo-ao/flask/releases/latest` via `curl`, com apenas os cabeçalhos `Accept: application/vnd.github+json` e `User-Agent: Flask/<versão em execução>`. Nada sobre o app inspecionado, as sessões ou o projeto vai na requisição.
- Da resposta usa só: `tag_name` (lida como `AppVersion`) e, no item de `assets` cujo `name` é exatamente `Flask-<versão>.dmg`, os campos `browser_download_url` e `digest` (`"sha256:<hex>"`). A conversão para `PublishedRelease` acontece nessa fronteira.

Porta `Installer` (application) → `BundleInstaller` (infrastructure), com as ferramentas do macOS:

| Passo | Comando |
|---|---|
| Baixar | `curl --fail --location --connect-timeout 10 --speed-limit 1024 --speed-time 30 -o <tmp>/Flask.dmg <url>` |
| SHA-256 | `shasum -a 256 <tmp>/Flask.dmg` |
| Montar | `hdiutil attach -nobrowse -readonly -mountpoint <tmp>/mnt <tmp>/Flask.dmg` |
| Ler assinatura | `codesign --verify --deep --strict <app>` e `codesign -dv <app>` (linha `TeamIdentifier=`), no bundle atual e no novo |
| Copiar | `ditto <tmp>/mnt/Flask.app <dir>/.Flask.app.new` |
| Trocar | renomear `Flask.app` → `.Flask.app.old`, `.Flask.app.new` → `Flask.app`, apagar `.Flask.app.old`. Se o segundo passo falha, `.Flask.app.old` volta a `Flask.app` |
| Desmontar | `hdiutil detach <tmp>/mnt` (sempre, inclusive em falha) |
| Reiniciar | processo destacado `/bin/sh -c 'while kill -0 <pid>; do sleep 0.2; done; open <bundle>'`, depois o Flask encerra |

## 8. Interface

Novo destino "Sobre" na navegação, último item, num grupo próprio, com ícone do Hugeicons ([ADR-0008](../docs/adr/0008-icones-hugeicons.md)). Quando o estado é `ReadyToRestart`, o item mostra um ponto âmbar (`ACCENT`), para que uma atualização instalada pela busca ao abrir seja vista sem entrar na aba.

A tela segue o sistema "Bancada" ([ADR-0012](../docs/adr/0012-sistema-visual-bancada.md)) e tem dois blocos:

1. **Identidade:** ícone do app, "Flask", a versão em execução (`theme::mono`) e o texto: "Debugger desktop para apps Flutter. Conecta ao VS Code e inspeciona o app em execução (console, requisições, CPU, memória, performance e widgets) sem exigir mudança no código do app. Nenhum dado do app inspecionado sai da sua máquina."
2. **Atualizações:** uma linha de estado e um botão.

| Estado | Linha de estado | Botão |
|---|---|---|
| `Unavailable` | "Atualização indisponível: <motivo>." | nenhum |
| `Idle` | "Nenhuma busca feita nesta execução." | "Buscar atualizações" |
| `Checking` | "Buscando atualizações…" | "Buscar atualizações", desabilitado |
| `UpToDate` | "Você está na versão mais recente. Verificado às HH:MM." | "Buscar atualizações" |
| `Installing` | "Instalando a versão X.Y.Z…" | "Buscar atualizações", desabilitado |
| `ReadyToRestart` | "Versão X.Y.Z instalada. Reinicie o Flask para usar." | "Reiniciar agora" (ação principal) |
| `Failed` | "Não foi possível atualizar: <motivo>." | "Buscar atualizações" |

Com `ReadyToRestart` e pelo menos uma sessão de debug conectada, aparece abaixo do botão: "Reiniciar encerra as sessões de debug conectadas."

Motivos de `Unavailable`:

- "o Flask não está rodando de um Flask.app";
- "mova o Flask para a pasta Aplicações antes de atualizar" (App Translocation);
- "sem permissão para escrever em <diretório>".

Motivos de `Failed`:

- "sem conexão com o GitHub";
- "o GitHub respondeu <status>";
- "a release <tag> não tem versão válida";
- "a release X.Y.Z não tem Flask-X.Y.Z.dmg";
- "o anexo Flask-X.Y.Z.dmg não tem SHA-256 publicado";
- "o download foi interrompido";
- "o SHA-256 do download não confere";
- "a assinatura da versão nova não confere";
- "falha ao instalar: <erro do sistema>".

## 9. Requisitos não funcionais

- A busca e a instalação rodam no runtime `tokio`; a interface nunca espera por elas.
- A consulta à release desiste em 10 s. O download desiste se ficar 30 s abaixo de 1 KB/s.
- Arquivos temporários ficam num diretório próprio em `$TMPDIR`, removido em qualquer desfecho.
- O bundle em execução nunca fica ausente: entre as renomeações, sempre existe `Flask.app` ou `.Flask.app.old`, e uma falha restaura `Flask.app`.

## 10. Critérios de aceite

- **CA-01** — Dado o texto `"v0.2.0"`, `"0.10.1"`, `"v0.2"` ou `"v1.0.0-beta.1"`, quando lido como `AppVersion`, então os dois primeiros viram versões e os dois últimos são rejeitados; e `0.10.1 > 0.9.9 > 0.2.0`.
- **CA-02** — Dada uma resposta do GitHub com `tag_name` `"v0.2.0"` e um anexo `Flask-0.2.0.dmg` com `digest` `"sha256:ab…"`, quando convertida, então vira `PublishedRelease { 0.2.0, <browser_download_url>, ab… }`; sem esse anexo, a falha é "a release 0.2.0 não tem Flask-0.2.0.dmg"; com o anexo sem `digest`, "o anexo Flask-0.2.0.dmg não tem SHA-256 publicado"; com `tag_name` `"nightly"`, "a release nightly não tem versão válida".
- **CA-03** — Dada a requisição montada para a release mais recente, então ela vai para `https://api.github.com/repos/danillo-ao/flask/releases/latest` e leva só os cabeçalhos `Accept` e `User-Agent: Flask/<versão em execução>`.
- **CA-04** — Dado um executável fora de um `.app`, dentro de um caminho com `AppTranslocation`, ou num diretório sem escrita, quando o Flask abre, então o estado é `Unavailable` com o motivo da seção 8 e o `ReleaseFeed` nunca é chamado.
- **CA-05** — Dado um Flask instalável, quando ele abre, então o `ReleaseFeed` é chamado uma vez sem ação do usuário; se a chamada falha, o estado é `Failed` e nenhuma mensagem aparece fora da aba Sobre.
- **CA-06** — Dada a versão em execução 0.1.0 e uma release publicada 0.1.0 (ou 0.0.9), quando a busca termina, então o estado é `UpToDate` e o `Installer` não é chamado.
- **CA-07** — Dada a versão em execução 0.1.0 e uma release publicada 0.2.0, quando o usuário clica "Buscar atualizações", então o `Installer` recebe essa release e, ao concluir, o estado é `ReadyToRestart { 0.2.0 }`, a aba mostra "Reiniciar agora" e o item "Sobre" da navegação mostra o ponto âmbar.
- **CA-08** — Dado o estado `Checking`, `Installing`, `ReadyToRestart` ou `Unavailable`, quando uma busca é pedida, então nem o `ReleaseFeed` nem o `Installer` são chamados de novo.
- **CA-09** — Dado o Team ID do bundle atual e o do novo, então `signature_matches` aceita (TEAM_A, TEAM_A), (nenhum, TEAM_A) e (nenhum, nenhum), e recusa (TEAM_A, TEAM_B) e (TEAM_A, nenhum).
- **CA-10** — Dado um `.dmg` baixado cujo SHA-256 difere do publicado, ou um bundle novo recusado por `signature_matches`, quando a instalação termina, então o estado é `Failed` com o motivo correspondente, o `Flask.app` original continua idêntico, e o diretório temporário e o volume montado foram removidos.
- **CA-11** — Dados um `Flask.app` e um bundle novo num diretório temporário, quando a troca roda, então o `Flask.app` passa a ser o novo e não sobra `.Flask.app.new` nem `.Flask.app.old`; quando a renomeação do novo falha, então o `Flask.app` original volta ao lugar.
- **CA-12** — Dados o PID atual e o caminho do bundle, quando o comando de reinício é montado, então ele espera o PID deixar de existir antes de chamar `open <bundle>`.
- **CA-13** — Dado o estado `ReadyToRestart`, quando há ao menos uma sessão de debug conectada, então a aba mostra "Reiniciar encerra as sessões de debug conectadas."; sem sessões conectadas, o aviso não aparece.
- **CA-14** — Dada a aba Sobre aberta, então ela mostra "Flask", a versão de `CARGO_PKG_VERSION` e o texto de descrição da seção 8.
