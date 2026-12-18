# SPEC-0001 — Bridge entre VS Code e Flask

| Campo | Valor |
|---|---|
| Status | Em implementação |
| Contexto | Bridge |
| Criada em | 2026-12-18 |
| Depende de | — |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O Flask precisa saber, em tempo real e sem configuração, quando um app Flutter é iniciado ou encerrado pelo VS Code e qual é a URI do VM Service desse app. Também precisa pedir ao VS Code que abra um arquivo numa linha. Decisões de base: [ADR-0003](../docs/adr/0003-descoberta-da-sessao-via-dap.md) e [ADR-0004](../docs/adr/0004-bridge-local-websocket-json-rpc.md).

## 2. Objetivo

Com o Flask aberto e a extensão **Flask Bridge** instalada, cada janela do VS Code se conecta sozinha ao Flask. Toda sessão de debug do tipo `dart` iniciada, que publica uma URI de VM Service ou que termina nessas janelas é informada ao Flask em menos de 500 ms. O Flask consegue abrir um arquivo numa linha e coluna no VS Code correto.

## 3. Fora de escopo

- Conectar o Flask ao VM Service (é a [SPEC-0002](SPEC-0002-debug-session-attachment.md)).
- Outros IDEs, sessões que não sejam do tipo `dart`, apps iniciados fora do VS Code.
- Repassar ao Flask a saída do Debug Console do VS Code (eventos DAP `output`).
- Qualquer escrita ou bloqueio de mensagens DAP.

## 4. Termos novos

Nenhum além dos já presentes no glossário: Bridge, Vínculo com o IDE, Arquivo de descoberta, Token da bridge, Sessão do IDE.

## 5. Modelo de domínio

**Agregado `IdeLink`** (Flask)

- Campos: `linkId`, `ideName`, `ideVersion`, `workspaceFolders`, `state` ∈ {`authenticating`, `connected`, `closed`}, `sessions: Map<SessionId, IdeDebugSession>`.
- Invariantes:
  - Só passa de `authenticating` para `connected` com token válido e `protocolVersion` igual à do Flask.
  - Uma `IdeDebugSession` pertence a exatamente um `IdeLink`. `SessionId` é único entre todos os links (o id do VS Code é um UUID).
  - Ao ir para `closed`, todas as sessões do link terminam.
- Eventos: `IdeLinkEstablished(linkId)`, `IdeLinkLost(linkId)`, `IdeSessionStarted(sessionId, name, workspaceFolder)`, `VmServiceUriReceived(sessionId, uri)`, `IdeSessionEnded(sessionId)`.

**Entidade `IdeDebugSession`**

- Campos: `sessionId`, `name`, `workspaceFolder?`, `vmServiceUri?`.
- Invariante: `vmServiceUri` é atribuído no máximo uma vez; um segundo valor diferente é ignorado e registrado em log.

`IdeSessionEnded` é emitido para cada sessão de um link que vai para `closed`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Publicar descoberta | Flask inicia | Servidor sobe em `127.0.0.1:0`; `bridge.json` é gravado |
| Retirar descoberta | Flask encerra normalmente | `bridge.json` é apagado se o `pid` nele for o do Flask |
| Autenticar link | `bridge.hello` recebido | Link vira `connected` ou a conexão é fechada com erro |
| Sincronizar sessões | Link conectado | Flask chama `ide.listSessions` e registra as sessões já em andamento |
| Registrar sessão | `session.started` | `IdeSessionStarted` |
| Registrar URI | `session.vmServiceAvailable` | `VmServiceUriReceived` |
| Encerrar sessão | `session.ended` | `IdeSessionEnded` |
| Abrir no editor | Evento `SourceLocationRequested` de qualquer contexto | `ide.openLocation` no link dono da sessão |

## 7. Contratos externos

### 7.1 Arquivo de descoberta

Caminho: `~/Library/Application Support/Flask/bridge.json`, permissão `0600`, diretório criado com `0700` se não existir.

```json
{ "protocolVersion": 1, "port": 53122, "token": "<base64url, 32 bytes>", "pid": 4242 }
```

A extensão considera o arquivo inválido se o JSON não tiver os quatro campos ou se não existir processo com o `pid`.

### 7.2 Transporte

- WebSocket em `ws://127.0.0.1:<port>/bridge`.
- Requisições de upgrade com cabeçalho `Origin` são recusadas com HTTP 403.
- Mensagens são JSON-RPC 2.0, um objeto por frame de texto. Lotes (arrays) não são suportados.
- Tamanho máximo de mensagem: 1 MiB. Mensagem maior fecha a conexão.

### 7.3 Mensagens da extensão para o Flask

| Método | Tipo | Parâmetros | Resposta |
|---|---|---|---|
| `bridge.hello` | requisição | `token: string`, `protocolVersion: int`, `ide: {name, version}`, `workspaceFolders: string[]` (URIs) | `{ flaskVersion: string }` ou erro `-32001` (token inválido) / `-32002` (versão incompatível) |
| `session.started` | notificação | `sessionId`, `name`, `workspaceFolder?` | — |
| `session.vmServiceAvailable` | notificação | `sessionId`, `vmServiceUri` | — |
| `session.ended` | notificação | `sessionId` | — |

Qualquer mensagem diferente de `bridge.hello` antes da autenticação fecha a conexão. Se `bridge.hello` não chegar em 5 s, a conexão é fechada.

### 7.4 Mensagens do Flask para a extensão

| Método | Tipo | Parâmetros | Resposta |
|---|---|---|---|
| `ide.listSessions` | requisição | — | `{ sessions: [{ sessionId, name, workspaceFolder?, vmServiceUri? }] }` |
| `ide.openLocation` | requisição | `uri` (`file:` ou `package:`), `line` (1-based), `column?` (1-based) | `{}` ou erro `-32010` (arquivo não encontrado) |

URIs `package:` são resolvidas pela extensão com o `package_config.json` do `workspaceFolder` da sessão.

### 7.5 Extensão: captura das sessões

- `vscode.debug.registerDebugAdapterTrackerFactory('dart', …)`.
- Início: `vscode.debug.onDidStartDebugSession` com `session.type === 'dart'`.
- URI: em `onDidSendMessage`, mensagem `{ type: 'event', event: 'dart.debuggerUris', body: { vmServiceUri } }`.
- Fim: `vscode.debug.onDidTerminateDebugSession`.
- Reconexão: a extensão observa o `bridge.json` (criação e alteração). Sem Flask disponível, tenta de novo com backoff exponencial de 1 s até 30 s. Ao reconectar, o Flask sincroniza via `ide.listSessions`.
- A extensão mantém em memória as sessões `dart` ativas mesmo sem Flask conectado, para responder `ide.listSessions`.
- Ativação: `onDebugResolve:dart` e `onStartupFinished`.

**Premissa a validar antes da aprovação:** o adapter DAP do SDK Dart estável emite `dart.debuggerUris` com `vmServiceUri` tanto em launch quanto em attach, em iOS, Android e macOS. Um spike com `fixtures/sample_app` confirma isso; se falhar, esta spec é rejeitada e substituída.

## 8. Interface

**Flask:** indicador permanente de vínculo no canto da janela:

- Nenhum link: "VS Code não conectado" com link para instruções de instalação da extensão.
- Um ou mais links: "VS Code conectado" e, ao passar o mouse, a lista de janelas (pastas do workspace).
- Versão incompatível: "Atualize a extensão Flask Bridge" (ou o Flask, conforme o lado mais antigo).

**VS Code:** item na barra de status, `Flask: conectado` / `Flask: desconectado`. Clique em desconectado tenta reconectar na hora.

## 9. Requisitos não funcionais

- Do evento DAP ao evento de domínio no Flask: p95 abaixo de 500 ms.
- Queda do Flask não gera erro visível no VS Code além do item de status.
- Queda de um link não afeta outros links nem sessões de outros links.
- O token nunca aparece em logs.

## 10. Critérios de aceite

- **CA-01** — Dado que o Flask iniciou, então `bridge.json` existe com `protocolVersion`, `port`, `token`, `pid`, permissão `0600`, e a porta aceita conexões só em `127.0.0.1`.
- **CA-02** — Dado que o Flask encerrou normalmente, então `bridge.json` não existe.
- **CA-03** — Dado um cliente que envia `bridge.hello` com token errado, então recebe erro `-32001` e a conexão é fechada.
- **CA-04** — Dado um cliente que conecta e não envia nada por 5 s, então a conexão é fechada.
- **CA-05** — Dado um cliente com `protocolVersion` diferente, então recebe erro `-32002` e o Flask mostra a mensagem de versão incompatível.
- **CA-06** — Dada uma requisição de upgrade com cabeçalho `Origin`, então o servidor responde 403.
- **CA-07** — Dado um link autenticado, quando a extensão envia `session.started` e depois `session.vmServiceAvailable`, então o Flask emite `IdeSessionStarted` e `VmServiceUriReceived` com os mesmos `sessionId` e URI.
- **CA-08** — Dado um link autenticado com duas sessões, quando a conexão cai, então o Flask emite `IdeLinkLost` e `IdeSessionEnded` para as duas sessões.
- **CA-09** — Dado que uma sessão `dart` já estava rodando quando o Flask abriu, quando a extensão conecta, então a sessão aparece no Flask com sua URI via `ide.listSessions`.
- **CA-10** — Dadas duas janelas do VS Code conectadas, quando o Flask pede `ide.openLocation` para uma sessão da segunda janela, então só a segunda janela abre o arquivo na linha pedida.
- **CA-11** — Dado o VS Code com a extensão, quando uma sessão de debug `dart` é iniciada com `fixtures/sample_app`, então a extensão envia `session.vmServiceAvailable` com uma URI `ws://127.0.0.1:…`.
- **CA-12** — Dado um `bridge.json` cujo `pid` não existe, então a extensão não tenta conectar e mostra `Flask: desconectado`.
- **CA-13** — Dado que o Flask foi fechado e reaberto, então a extensão reconecta sozinha em até 2 s após o novo `bridge.json` ser gravado.
