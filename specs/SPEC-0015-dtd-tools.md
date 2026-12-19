# SPEC-0015 — Ferramentas do Dart Tooling Daemon

| Campo | Valor |
|---|---|
| Status | Proposta |
| Contexto | DTD |
| Criada em | 2026-12-19 |
| Depende de | SPEC-0001 |
| Altera | SPEC-0001 (seção 7.4: novo método `ide.getDtdUri`) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O Dart Tooling Daemon (DTD) é o barramento local pelo qual IDE, DevTools e outras ferramentas Dart registram serviços e trocam eventos. Quando uma integração falha (o DevTools não vê o app, um serviço não aparece), o desenvolvedor de ferramentas precisa ver o que está registrado no DTD, chamar um método e observar os streams. O Dart-Code já inicia um DTD por janela do VS Code.

## 2. Objetivo

Com uma janela do VS Code vinculada, o Flask conecta ao DTD dela e mostra: os serviços registrados com seus métodos, um formulário para chamar um método de leitura com parâmetros JSON e ver a resposta, e um monitor de eventos dos streams que o usuário escolher.

## 3. Fora de escopo

- Registrar serviços no DTD ou publicar eventos (`registerService`, `postEvent`).
- Métodos que escrevem ou agem (gravar arquivo, hot reload pelo `Editor`, mudar raízes do workspace).
- Iniciar um DTD próprio.
- DTDs de janelas que não estão vinculadas ao Flask.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| DTD | `Dtd` | Dart Tooling Daemon: servidor JSON-RPC local que liga ferramentas Dart de uma janela do IDE. |
| URI do DTD | `DtdUri` | Endereço WebSocket do DTD de uma janela do VS Code. |
| Serviço do DTD | `DtdService` | Conjunto de métodos registrados sob um nome (ex.: `FileSystem`, `ConnectedApp`, `Editor`). |
| Chamada de leitura | `ReadOnlyCall` | Chamada a um método do DTD cujo nome, sem o prefixo do serviço, começa com `get`, `list` ou `read`. |

## 5. Modelo de domínio

**Value object `DtdUri`**: WebSocket `ws://` com host de loopback (`127.0.0.1`, `::1` ou `localhost`). Outro host é recusado.

**Value object `DtdMethodName`**: `service.method`. `isReadOnly` quando `method` começa com `get`, `list` ou `read` (minúsculo, seguido de maiúscula ou fim).

**Agregado `DtdConnection`** (um por `IdeLink`)

- Campos: `uri`, `state` ∈ {`connecting`, `connected`, `failed`, `closed`}, `services: Map<name, List<method>>`, `subscriptions: Set<streamId>`, `events` (buffer de **5 000** mais recentes).
- Invariantes: só chamadas com `isReadOnly` saem para o DTD; o buffer descarta os mais antigos.
- Eventos: `DtdConnected`, `DtdServicesListed`, `DtdEventReceived`, `DtdDisconnected`.

**Entidade `DtdCall`**: `method`, `params: JSON object`, `state` ∈ {`running`, `succeeded`, `failed`}, `result?`, `error?`. Invariante: `params` precisa ser um objeto JSON válido.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Obter URI | `IdeLinkEstablished` | Pede a URI à extensão |
| Conectar | URI recebida | `DtdConnected` ou `failed` |
| Listar serviços | `DtdConnected`, usuário clica "Atualizar" | `DtdServicesListed` |
| Chamar método | Usuário | `DtdCall`; recusado no domínio se não for de leitura |
| Assinar stream | Usuário informa um `streamId` | `streamListen` |
| Cancelar assinatura | Usuário | `streamCancel` |
| Desconectar | `IdeLinkLost` ou queda do socket | `DtdDisconnected` |

## 7. Contratos externos

**Bridge (altera SPEC-0001, seção 7.4)**: nova requisição do Flask para a extensão.

| Método | Parâmetros | Resposta |
|---|---|---|
| `ide.getDtdUri` | — | `{ dtdUri: string \| null }` |

A extensão obtém a URI do DTD que o Dart-Code já mantém para a janela (a mesma que o comando "Dart: Copy DTD URI to Clipboard" copia). **Premissa a validar antes da aprovação:** existe um meio público e estável no Dart-Code para obter essa URI sem interação do usuário. Um spike confirma; se falhar, esta spec é rejeitada e substituída.

**DTD** (JSON-RPC 2.0 sobre WebSocket):

| Método | Uso |
|---|---|
| `getRegisteredServices` | Serviços e métodos registrados (`dtdServices` e `clientServices`) |
| `<service>.<method>` | Só os de leitura (ex.: `ConnectedApp.getVmServices`, `FileSystem.getProjectRoots`, `FileSystem.readFileAsString`, `FileSystem.listDirectoryContents`, `Editor.getDevices`, `Editor.getDebugSessions`) |
| `streamListen {streamId}` / `streamCancel {streamId}` | Monitor de eventos; eventos chegam como notificação `streamNotify` |

Timeout de chamada: 10 s. Respostas acima de 1 MiB são truncadas na exibição, com aviso.

## 8. Interface

- Tela "DTD": URI e estado da conexão no topo (status pill).
- Coluna de serviços: árvore serviço → métodos; métodos que não são de leitura aparecem desabilitados com a dica "O Flask só chama métodos de leitura."
- Painel de chamada: método selecionado, editor de parâmetros JSON com validação, botão "Chamar", resposta formatada e tempo de resposta.
- Monitor: campo de `streamId` com sugestões (`ConnectedApp`, `Editor`, `Service`, `File`), lista de assinaturas ativas e lista de eventos (horário, stream, tipo, dados expansíveis) com "Limpar".
- Estados: sem IDE vinculado; DTD indisponível ("A extensão Dart não informou um DTD para esta janela."); falha de conexão com motivo.

## 9. Requisitos não funcionais

- Evento recebido até a linha visível: p95 abaixo de 200 ms.
- Queda do DTD não afeta a sessão de debug nem a bridge.

## 10. Critérios de aceite

- **CA-01** — Dado `dtdUri = ws://192.168.0.2:1234/abc`, então a conexão não é tentada e o estado é `failed` com "host não local".
- **CA-02** — Dado `FileSystem.readFileAsString`, então `isReadOnly = true`; dado `FileSystem.writeFileAsString`, então `false`.
- **CA-03** — Dado `Editor.getDevices`, então `isReadOnly = true`; dado `Editor.hotReload`, então `false`.
- **CA-04** — Dada uma chamada a `Editor.hotReload`, então nenhuma mensagem sai para o DTD e a chamada termina `failed`.
- **CA-05** — Dados parâmetros `[1, 2]`, então a chamada é recusada por não ser objeto JSON.
- **CA-06** — Dado um DTD falso com `getRegisteredServices` retornando o serviço `ConnectedApp` com `getVmServices`, então a coluna mostra esse método habilitado.
- **CA-07** — Dado `streamListen('Editor')` e uma notificação `streamNotify` com `streamId = Editor`, então `DtdEventReceived` é emitido.
- **CA-08** — Dados 5 001 eventos, então restam os 5 000 mais recentes.
- **CA-09** — Dado `ide.getDtdUri` retornando `null`, então a tela mostra "DTD indisponível" e nenhuma conexão é tentada.
- **CA-10** — Dado um ciclo completo de uso, então nenhum `registerService` ou `postEvent` foi enviado.
