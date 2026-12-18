# Linguagem ubíqua

Glossário único do projeto. Docs, specs, código, interface e conversas usam estes termos com estes significados. Termo novo entra aqui **pela spec que o introduz** (este arquivo não é uma spec e pode ser atualizado).

| Termo | Nome no código | Contexto | Definição |
|---|---|---|---|
| App alvo | `TargetApp` | Session | O app Flutter em execução que está sendo inspecionado. |
| Sessão de debug | `DebugSession` | Session | Vínculo do Flask com um app alvo, criado a partir de uma sessão do IDE. Identificada pelo `SessionId`. |
| Sessão do IDE | `IdeDebugSession` | Bridge | Sessão de debug do tipo `dart` iniciada no VS Code, como o VS Code a vê. |
| Sessão ativa | `activeSession` | Session | A sessão que a interface está mostrando no momento. |
| VM Service | `VmService` | Session | Protocolo JSON-RPC sobre WebSocket exposto pela Dart VM em debug e profile. |
| URI do VM Service | `VmServiceUri` | Session | Endereço WebSocket do VM Service recebido do IDE. Sempre aponta para o DDS. |
| DDS | — | Session | Dart Development Service. Proxy que permite vários clientes no mesmo VM Service. |
| Modo de build | `BuildMode` | Session | `debug`, `profile` ou `release`. O Flask só funciona nos dois primeiros. |
| Isolate | `IsolateRef` | Shared Kernel | Unidade de execução isolada da Dart VM, com heap próprio. |
| Isolate principal | `mainIsolate` | Session | O isolate que roda a UI do Flutter (`main`). Alvo padrão das ferramentas. |
| Stream (do VM Service) | `VmStream` | Session | Canal de eventos do VM Service: `Isolate`, `Debug`, `GC`, `Stdout`, `Stderr`, `Logging`, `Extension`, `Timeline`. |
| Extensão de serviço | `ServiceExtension` | Session | Método `ext.*` registrado pelo app ou pelo framework e chamável pelo VM Service. |
| Bridge | `Bridge` | Bridge | Canal local entre a extensão do VS Code e o Flask. |
| Vínculo com o IDE | `IdeLink` | Bridge | Estado da conexão autenticada com a extensão. |
| Arquivo de descoberta | `DiscoveryFile` | Bridge | `bridge.json`, onde o Flask publica porta e token para a extensão. |
| Token da bridge | `BridgeToken` | Bridge | Segredo aleatório gerado a cada execução do Flask, exigido no handshake. |
| Localização de código | `SourceLocation` | Shared Kernel | Arquivo, linha e coluna para abrir no editor. |
| Entrada de log | `LogEntry` | Console | Uma linha ou registro emitido pelo app alvo, com origem, nível, horário e isolate. |
| Origem do log | `LogSource` | Console | `stdout`, `stderr`, `logging` (`dart:developer log`) ou `flutterError`. |
| Avaliação | `Evaluation` | Console | Expressão Dart avaliada no isolate e seu resultado. |
| Transação HTTP | `HttpTransaction` | Network | Uma requisição HTTP e sua resposta, com tempos, cabeçalhos e corpos. |
| Gravação de network | `NetworkCapture` | Network | Coleta de transações de uma sessão, ligada ou pausada pelo usuário. |
| Amostra de CPU | `CpuSample` | CPU Profiler | Stack capturado num instante pelo profiler da VM. |
| Período de amostragem | `SamplingPeriod` | CPU Profiler | Intervalo entre amostras, em microssegundos. |
| Gravação de CPU | `CpuRecording` | CPU Profiler | Intervalo marcado pelo usuário cujas amostras formam um perfil. |
| Perfil de CPU | `CpuProfile` | CPU Profiler | Conjunto de amostras e funções de uma gravação. |
| Árvore de chamadas | `CallTree` | CPU Profiler | Visão top-down: de quem chama para quem é chamado. |
| Bottom-up | `BottomUpTree` | CPU Profiler | Visão invertida: das funções onde o tempo foi gasto para seus chamadores. |
| Tempo próprio | `selfTime` | CPU Profiler | Tempo em que a função estava no topo do stack. |
| Tempo total | `totalTime` | CPU Profiler | Tempo em que a função estava em qualquer posição do stack. |
| Uso de heap | `heapUsage` | Memory | Bytes ocupados por objetos Dart no heap. |
| Capacidade de heap | `heapCapacity` | Memory | Bytes reservados para o heap. |
| Memória externa | `externalUsage` | Memory | Bytes fora do heap Dart retidos por objetos Dart (ex.: imagens). |
| RSS | `rss` | Memory | Memória residente do processo inteiro, segundo o sistema operacional. |
| Amostra de memória | `MemorySample` | Memory | Uso de heap, capacidade, externa e RSS num instante. |
| Evento de GC | `GcEvent` | Memory | Uma coleta de lixo reportada pela VM. |
| Perfil de alocação | `AllocationSnapshot` | Memory | Contagem de instâncias e bytes por classe num instante. |
| Frame | `FrameTiming` | Performance | Um quadro renderizado pelo Flutter, com tempo de build (UI) e de raster. |
| Taxa de atualização | `RefreshRate` | Performance | Frequência do display do app alvo em Hz. |
| Orçamento de frame | `frameBudget` | Performance | `1 / taxa de atualização`. A 60 Hz, 16,67 ms. |
| Jank | `isJank` | Performance | Frame cujo build ou raster excedeu o orçamento de frame. |
| Timeline | `TimelineTrace` | Performance | Eventos de rastreamento da VM e do engine num intervalo. |
| Controle de execução | — | Session | Pause, resume, step, breakpoints e kill. **Exclusivo do VS Code.** O Flask nunca o exerce. |
