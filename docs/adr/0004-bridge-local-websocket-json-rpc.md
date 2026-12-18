# ADR-0004 — Bridge local por WebSocket com JSON-RPC 2.0 e arquivo de descoberta

| Campo | Valor |
|---|---|
| Status | Proposta |
| Data | 2026-12-18 |
| Substitui | — |

## Contexto

Extensão e Flask são processos separados que precisam trocar mensagens nos dois sentidos, em tempo real. A extensão precisa achar o Flask sem configuração, e nenhum outro processo deve conseguir se passar pela extensão.

## Decisão

- O **Flask é o servidor**: abre um WebSocket em `127.0.0.1` numa porta efêmera escolhida pelo sistema.
- **Arquivo de descoberta:** ao iniciar, o Flask grava `~/Library/Application Support/Flask/bridge.json` com `protocolVersion`, `port`, `token` e `pid`, permissão `0600`. Apaga o arquivo ao encerrar.
- **Token:** 32 bytes aleatórios de gerador criptográfico, em base64url, novos a cada execução. A primeira mensagem da extensão é `bridge.hello` com o token. Sem token válido em 5 s, o Flask fecha a conexão.
- **Protocolo:** JSON-RPC 2.0 sobre o WebSocket, nos dois sentidos. Notificações para eventos, requisições para comandos com resposta.
- **Versionamento:** `protocolVersion` inteiro. Versões diferentes recusam a conexão com erro claro para o usuário.

O contrato de mensagens é definido na [SPEC-0001](../../specs/SPEC-0001-ide-bridge.md).

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Extensão como servidor | Cada janela do VS Code tem sua instância da extensão; o Flask teria que descobrir N servidores |
| Unix domain socket | Ótimo em macOS, mas a API de WebSocket em Node e Dart é mais simples e serve para portar a outros sistemas |
| Porta fixa | Conflito com outros processos e não resolve autenticação |
| gRPC | Dependência e geração de código desproporcionais para poucas mensagens |

## Consequências

- Várias janelas do VS Code podem se conectar ao mesmo Flask ao mesmo tempo; cada uma é um `IdeLink`.
- O caminho do arquivo de descoberta depende do Flask **não** rodar em App Sandbox ([ADR-0005](0005-distribuicao-sem-app-sandbox.md)).
- Se o Flask for encerrado à força, o `bridge.json` fica para trás; a extensão detecta pelo `pid` que o processo não existe.
