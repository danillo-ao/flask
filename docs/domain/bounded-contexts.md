# Bounded contexts

## Mapa de contextos

```mermaid
flowchart LR
    BR[Bridge<br/>integração com IDE]
    SE[Session<br/>sessão de debug]
    CO[Console]
    NE[Network]
    CP[CPU Profiler]
    ME[Memory]
    PE[Performance]
    SK[[Shared Kernel]]

    BR -- "IdeSessionStarted<br/>VmServiceUriReceived<br/>IdeSessionEnded" --> SE
    SE -- "SessionConnected<br/>IsolateStarted / IsolateExited<br/>SessionDisconnected" --> CO
    SE --> NE
    SE --> CP
    SE --> ME
    SE --> PE
    CO -- "SourceLocationRequested" --> BR
```

Todos os contextos dependem do **Shared Kernel** (não desenhado nas setas).

| Relação | Tipo (DDD) | Observação |
|---|---|---|
| Bridge → Session | Customer/Supplier por eventos publicados | Bridge informa o que o IDE viu; Session decide se e como conectar |
| Session → contextos de ferramenta | Open Host Service | Session publica o ciclo de vida da sessão e dos isolates; cada ferramenta reage |
| Contextos → VM Service | Anticorruption Layer | Cada contexto tem seu próprio adaptador sobre `package:vm_service` e traduz para seu modelo |
| Contextos → Bridge | Customer/Supplier | Qualquer contexto pode publicar `SourceLocationRequested`; Bridge executa no IDE |

## Shared Kernel

Pequeno de propósito. Só entra aqui o que **todos** os contextos precisam com o mesmo significado.

| Tipo | Descrição |
|---|---|
| `SessionId` | Identificador da sessão de debug, igual ao id da sessão no IDE |
| `IsolateRef` | Id e nome de um isolate dentro de uma sessão |
| `Micros` | Instante ou duração em microssegundos no relógio do VM (o mesmo da timeline) |
| `SourceLocation` | URI de arquivo + linha + coluna |
| `Result<T, E>` | Resultado de operação que pode falhar de forma esperada |
| `DomainEvent` | Base de eventos: ocorreu em, `SessionId` quando aplicável |

## Contextos

### Bridge

**Responsabilidade:** manter o canal com o VS Code, autenticar a extensão, traduzir mensagens da bridge em eventos e executar comandos no IDE.

- Agregado **`IdeLink`**: um por janela do VS Code conectada. Estado do canal (`autenticando`, `conectado`, `encerrado`), dados do IDE e pastas do workspace.
- Entidade **`IdeDebugSession`**: sessão de debug do tipo `dart` vista pelo IDE. Invariante: pertence a exatamente um `IdeLink`; quando o link cai, suas sessões terminam.
- Eventos publicados: `IdeLinkEstablished`, `IdeLinkLost`, `IdeSessionStarted`, `VmServiceUriReceived`, `IdeSessionEnded`.
- Spec: [SPEC-0001](../../specs/SPEC-0001-ide-bridge.md).

### Session

**Responsabilidade:** ciclo de vida da conexão com o VM Service de cada app e o conjunto de isolates.

- Agregado **`DebugSession`**: `SessionId`, `VmServiceUri`, estado de conexão, modo de build, isolates, isolate principal. Invariantes: só conecta a URIs de loopback; o isolate principal pertence ao conjunto de isolates vivos; o Flask nunca altera o estado de execução.
- Eventos publicados: `SessionDiscovered`, `SessionConnected`, `SessionConnectionFailed`, `IsolateStarted`, `IsolateExited`, `IsolateReloaded`, `MainIsolateChanged`, `SessionDisconnected`.
- Spec: [SPEC-0002](../../specs/SPEC-0002-debug-session-attachment.md).

### Console

**Responsabilidade:** saída do app (stdout, stderr, `dart:developer log`, erros do Flutter) e avaliação de expressões.

- Agregado **`ConsoleLog`** (um por sessão): buffer circular de `LogEntry`.
- Entidade **`Evaluation`**: expressão avaliada e seu resultado.
- Spec: [SPEC-0003](../../specs/SPEC-0003-debug-console.md).

### Network

**Responsabilidade:** captura e exibição de transações HTTP e estatísticas de sockets feitas por `dart:io`.

- Agregado **`NetworkCapture`** (um por sessão): estado de gravação e `HttpTransaction`s.
- Spec: [SPEC-0004](../../specs/SPEC-0004-network-inspector.md).

### CPU Profiler

**Responsabilidade:** gravar amostras de CPU num intervalo e apresentá-las como árvore de chamadas, bottom-up e flame chart.

- Agregado **`CpuRecording`**: estado da gravação e período de amostragem.
- Value object **`CpuProfile`**: amostras e funções; serviço de domínio **`CallTreeBuilder`**.
- Spec: [SPEC-0005](../../specs/SPEC-0005-cpu-profiler.md).

### Memory

**Responsabilidade:** uso de heap ao longo do tempo, eventos de GC e perfis de alocação por classe.

- Agregado **`MemoryTimeline`**: série de `MemorySample` e `GcEvent`.
- Agregado **`AllocationSnapshot`**: estatísticas por classe num instante; serviço de domínio **`AllocationDiff`**.
- Spec: [SPEC-0006](../../specs/SPEC-0006-memory-monitor.md).

### Performance

**Responsabilidade:** tempos de frame do Flutter, detecção de jank e eventos de timeline de um frame.

- Agregado **`FrameTimeline`**: `FrameTiming`s e `RefreshRate`.
- Value object **`TimelineTrace`**: eventos de timeline de um intervalo.
- Spec: [SPEC-0007](../../specs/SPEC-0007-frame-performance.md).
