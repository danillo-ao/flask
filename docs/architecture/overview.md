# Visão de arquitetura

## Contexto do sistema

```mermaid
flowchart TB
    DEV([Desenvolvedor])
    subgraph Mac[macOS do desenvolvedor]
        subgraph VSC[VS Code]
            DART[Extensão Dart-Code]
            BRIDGE[Extensão Flask Bridge]
        end
        ADAPTER[Debug adapter Dart<br/>flutter run --machine]
        DDS[DDS<br/>Dart Development Service]
        FLASK[Flask.app]
        DISC[(bridge.json<br/>~/Library/Application Support/Flask)]
    end
    subgraph Device[Simulador, emulador, device ou o próprio Mac]
        APP[App Flutter<br/>Dart VM]
    end

    DEV --> VSC
    DEV --> FLASK
    DART <-- DAP --> ADAPTER
    ADAPTER --> DDS
    DDS <-- VM Service --> APP
    BRIDGE -. DebugAdapterTracker .-> DART
    FLASK -- escreve --> DISC
    BRIDGE -- lê --> DISC
    BRIDGE <-- WebSocket JSON-RPC --> FLASK
    FLASK <-- WebSocket VM Service --> DDS
```

| Componente | Responsabilidade | Tecnologia |
|---|---|---|
| **Flask.app** | Interface, modelo de domínio, conexão com o VM Service, servidor da bridge | Rust (`tokio` + `egui`), macOS |
| **Flask Bridge** | Observar sessões de debug Dart no VS Code e repassá-las ao Flask; executar comandos de IDE pedidos pelo Flask | Extensão VS Code (TypeScript) |
| **Dart-Code** | Extensão oficial que inicia o app e fala DAP com o debug adapter | Terceiro, não modificado |
| **DDS** | Multiplexa clientes do VM Service. Permite que VS Code, DevTools e Flask fiquem conectados ao mesmo tempo | Parte do SDK Dart |
| **App Flutter** | O processo inspecionado | Do usuário, não modificado |

Decisões que fundamentam este desenho: [ADR-0007](../adr/0007-flask-app-em-rust.md) (substitui o [ADR-0002](../adr/0002-stack-flutter-macos-e-extensao-typescript.md)), [ADR-0003](../adr/0003-descoberta-da-sessao-via-dap.md), [ADR-0004](../adr/0004-bridge-local-websocket-json-rpc.md), [ADR-0005](../adr/0005-distribuicao-sem-app-sandbox.md).

## Fluxo principal: do F5 à sessão conectada

```mermaid
sequenceDiagram
    autonumber
    participant U as Desenvolvedor
    participant D as Dart-Code
    participant B as Flask Bridge
    participant F as Flask.app
    participant V as VM Service (DDS)

    F->>F: inicia servidor em 127.0.0.1:porta efêmera
    F->>F: grava bridge.json (porta, token, pid)
    B->>B: lê bridge.json, conecta
    B->>F: bridge.hello(token, versão, IDE)
    F-->>B: ok
    U->>D: F5
    D->>B: (tracker) sessão de debug "dart" iniciada
    B->>F: session.started(sessionId, nome, workspace)
    D-->>B: (tracker) evento DAP dart.debuggerUris
    B->>F: session.vmServiceAvailable(sessionId, vmServiceUri)
    F->>V: conecta via WebSocket
    F->>V: getVM, streamListen(...)
    V-->>F: isolates, eventos em tempo real
    U->>D: Shift+F5
    D->>B: (tracker) sessão encerrada
    B->>F: session.ended(sessionId)
    F->>V: fecha conexão
```

## Fluxo reverso: Flask pede algo ao VS Code

```mermaid
sequenceDiagram
    participant U as Desenvolvedor
    participant F as Flask.app
    participant B as Flask Bridge
    participant C as VS Code

    U->>F: clica num frame do stack trace
    F->>B: ide.openLocation(uri, linha, coluna)
    B->>C: showTextDocument + seleção
    B-->>F: ok
```

## Fronteiras de confiança

| Fronteira | Ameaça | Mitigação |
|---|---|---|
| Servidor da bridge | Outro processo local ou página web se conectando ao Flask | Escuta só em `127.0.0.1`; token aleatório de 256 bits exigido no `bridge.hello`; rejeita requisições HTTP com cabeçalho `Origin` |
| `bridge.json` | Leitura do token por outro usuário | Permissão `0600`, dentro do home do usuário |
| Mensagens da bridge | Payload malformado ou hostil | Validação de esquema na infraestrutura antes de virar comando de aplicação |
| VM Service | URI forjada apontando para outro host | Só aceita URIs com host de loopback (`127.0.0.1`, `localhost`, `::1`) |
| Dados do app | Vazamento de bodies HTTP, logs | Nada é persistido em disco sem ação explícita do usuário; nada é enviado para fora da máquina |

## Requisitos de qualidade transversais

- **Latência:** um evento no app aparece na interface do Flask em até 500 ms (exceto onde a spec definir polling com outro intervalo).
- **Memória do Flask:** buffers de dados por sessão têm teto fixo definido em cada spec; o mais antigo é descartado primeiro.
- **Resiliência:** queda do VS Code, da extensão ou do app nunca derruba o Flask. Cada sessão falha de forma isolada.
- **Concorrência:** várias sessões de debug simultâneas são suportadas; a interface mostra uma sessão ativa por vez.
