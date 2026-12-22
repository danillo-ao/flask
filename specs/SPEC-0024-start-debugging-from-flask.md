# SPEC-0024 — Iniciar o app em debug pelo VS Code a partir do Flask

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Bridge |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0001, SPEC-0002 |
| Altera | SPEC-0001 (seções 7.4 e 7.5), SPEC-0002 (seção 8, estado vazio) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Com o VS Code conectado e nenhum app rodando, o Flask hoje só diz "Rode seu app Flutter pelo VS Code (F5)" ([SPEC-0002](SPEC-0002-debug-session-attachment.md), seção 8). O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)), tela "Visão geral · nenhum app Flutter", lista os projetos abertos no VS Code com o estado de cada um ("parado", "sem Flutter") e oferece "Executar em debug" e "Atualizar lista".

Iniciar uma sessão de debug não é controle de execução sobre o VM Service: quem cria e controla a sessão é o VS Code, pelo Dart-Code. O Flask só pede ao VS Code que inicie, do mesmo jeito que o usuário faria com F5. Isso preserva as invariantes: o Flask continua sem chamar nenhum método proibido, sem iniciar DDS e sem mexer no build do app.

## 2. Objetivo

Sem app em execução e com pelo menos uma janela do VS Code vinculada, o estado vazio lista as pastas de workspace das janelas, marcando quais são projetos Flutter e quais já têm uma sessão. O usuário escolhe um projeto Flutter parado e clica "Executar em debug": o VS Code inicia a sessão como no F5, e o Flask a anexa pelo fluxo normal das SPEC-0001 e 0002.

## 3. Fora de escopo

- Escolher o dispositivo, o flavor ou o arquivo de entrada: valem a configuração e o dispositivo selecionados no VS Code.
- Parar, reiniciar ou anexar (`attach`) sessões pelo Flask.
- Projetos fora das pastas de workspace das janelas vinculadas.
- Rodar `flutter run` sem o VS Code.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Projeto do workspace | `WorkspaceProject` | Pasta de workspace de uma janela vinculada, com o link dono, se é um projeto Flutter e se tem sessão do IDE em andamento. |

## 5. Modelo de domínio

**Value object `WorkspaceProject`**: `linkId`, `folderUri`, `name` (último segmento), `kind` ∈ {`flutter`, `dart`, `other`}, `running: bool`.

- Invariantes:
  - `kind = flutter` quando o `pubspec.yaml` da pasta declara `flutter` em `dependencies` com `sdk: flutter`; `dart` quando há `pubspec.yaml` sem isso; `other` sem `pubspec.yaml`.
  - `running` é verdadeiro quando existe `IdeDebugSession` do mesmo link com `workspaceFolder` igual a `folderUri`.
  - Só `kind = flutter` com `running = false` pode ser iniciado.
- Eventos: `DebugStartRequested(linkId, folderUri)`, `DebugStartFailed(linkId, folderUri, reason)`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Listar projetos | Estado vazio aberto, `IdeLinkEstablished`, `IdeSessionStarted/Ended` ou "Atualizar lista" | Monta os `WorkspaceProject` lendo o `pubspec.yaml` de cada pasta |
| Executar em debug | Usuário clica "Executar em debug" num projeto | `DebugStartRequested`; `ide.startDebugging` no link dono |
| Falhar ao iniciar | Erro na resposta ou `started: false` | `DebugStartFailed` com o motivo |

A sessão iniciada chega pelo `session.started` normal da SPEC-0001; nada mais muda no fluxo de anexação.

## 7. Contratos externos

Acréscimo à SPEC-0001, seção 7.4:

| Método | Tipo | Parâmetros | Resposta |
|---|---|---|---|
| `ide.startDebugging` | requisição | `workspaceFolder` (URI) | `{ started: bool }` ou erro `-32020` (pasta não pertence à janela) |

Acréscimo à seção 7.5 (extensão):

- A extensão procura, no `launch.json` da pasta, a primeira configuração com `type: 'dart'` e `request: 'launch'`. Se encontra, chama `vscode.debug.startDebugging(folder, nomeDaConfiguracao)`. Se não, chama `vscode.debug.startDebugging(folder, { type: 'dart', request: 'launch', name: 'Flutter' })`.
- `started` é o booleano devolvido por `startDebugging`.

O `pubspec.yaml` é lido pelo Flask no disco local, só leitura, a partir do caminho da URI `file:`. Pastas com outro esquema (remotas) ficam como `other`.

## 8. Interface

O estado vazio "Nenhum app Flutter em execução" (SPEC-0002) ganha, quando há link:

- Lista "Projetos no VS Code": nome, caminho e etiqueta ("parado", "rodando", "sem Flutter").
- Botão "Executar em debug" no projeto selecionado (desabilitado para "rodando" e "sem Flutter") e "Atualizar lista".
- Depois do clique: "Iniciando pelo VS Code…" até a sessão aparecer ou falhar; em falha, a mensagem com o motivo.
- Linha de dica: "O Flask detecta o app assim que ele inicia em debug."

Sem link, o estado vazio continua o da SPEC-0001.

## 9. Requisitos não funcionais

- Ler os `pubspec.yaml` de 20 pastas em menos de 100 ms, fora da thread de UI.
- `ide.startDebugging` tem timeout de 10 s; nenhuma escrita é feita em arquivos do projeto.

## 10. Critérios de aceite

- **CA-01** — Dada uma pasta com `pubspec.yaml` que declara `flutter: sdk: flutter`, então ela é listada como `flutter`; sem essa dependência, `dart`; sem `pubspec.yaml`, `other`.
- **CA-02** — Dada uma sessão do IDE com `workspaceFolder` igual à pasta, então o projeto aparece como "rodando" e o botão fica desabilitado.
- **CA-03** — Dado um projeto Flutter parado, quando o usuário clica "Executar em debug", então o Flask envia `ide.startDebugging` com a URI da pasta ao link dono dela.
- **CA-04** — Dado um `launch.json` com configuração `dart`/`launch` chamada "app", então a extensão chama `startDebugging` com o nome "app".
- **CA-05** — Dada uma pasta sem `launch.json`, então a extensão chama `startDebugging` com a configuração padrão `{ type: 'dart', request: 'launch', name: 'Flutter' }`.
- **CA-06** — Dada uma resposta `started: false` ou um erro, então a interface mostra a falha e o botão volta a ficar disponível.
- **CA-07** — Dada a pasta que não pertence à janela, então a extensão responde `-32020`.
- **CA-08** — Dado um ciclo completo iniciar → anexar → encerrar, então nenhum método da lista proibida da SPEC-0002 foi chamado e nenhum arquivo do projeto foi alterado.
