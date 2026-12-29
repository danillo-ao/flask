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
| Modo de build alterado | `BuildModeChanged` | Session | Evento publicado quando uma sessão conectada como `profile` passa a `debug`, porque o framework registrou `ext.flutter.debugPaint` depois do handshake ([SPEC-0019](../../specs/SPEC-0019-late-build-mode-detection.md)). |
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
| Origem do log | `LogSource` | Console | `stdout`, `stderr`, `logging` (`dart:developer log`), `flutterError`, `gc` ou `extension` (SPEC-0011). |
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
| Rastreamento aprimorado | `EnhancedTracing` | Performance | Opções do framework que adicionam à timeline um evento por build de widget, layout ou paint de render object. |
| Rebuild stats | `RebuildStats` | Performance | Contagem de rebuilds por local de criação de widget, por frame e acumulada. |
| Evento de extensão | `ExtensionEvent` | Console | Evento do stream `Extension` com `extensionKind` e `extensionData`, emitido pelo framework ou pelo app via `postEvent`. |
| Árvore de widgets | `WidgetTree` | Inspector | Snapshot da hierarquia de widgets do app alvo num instante, como o inspector do framework a descreve. |
| Nó de widget | `WidgetNode` | Inspector | Um widget da árvore: id no inspector, tipo, descrição, local de criação e filhos. |
| Widget do projeto | `createdByLocalProject` | Inspector | Widget cuja criação está num arquivo do projeto do usuário, não do SDK nem de pacotes. |
| Modo de seleção | `selectMode` | Inspector | Estado em que um toque no app seleciona o widget sob o dedo em vez de chegar ao app. |
| Grupo de objetos | `ObjectGroup` | Inspector | Nome sob o qual o inspector do framework retém referências; liberado ao descartar o grupo. |
| Árvore de semântica | `SemanticsTree` | Accessibility | Hierarquia de nós de acessibilidade que o Flutter entrega às tecnologias assistivas. |
| Nó de semântica | `SemanticsNode` | Accessibility | Um nó da árvore de semântica: id, retângulo, rótulo, valor, dica, ações e flags. |
| Problema de acessibilidade | `A11yIssue` | Accessibility | Violação de uma regra de acessibilidade num nó, com regra, severidade e nó. |
| Alvo de toque mínimo | `minTapTarget` | Accessibility | Menor lado aceitável de um nó tocável: 44 pt em iOS e macOS, 48 dp nas demais plataformas. |
| Análise de tamanho | `SizeAnalysis` | App Size | Árvore de tamanhos de um pacote do app, lida de um arquivo gerado com `--analyze-size`. |
| Nó de tamanho | `SizeNode` | App Size | Parte do pacote com nome, tamanho em bytes e filhos. |
| Diferença de tamanho | `SizeDiff` | App Size | Comparação nó a nó entre duas análises de tamanho. |
| Deep link | `DeepLink` | Deep Links | URL declarada pelo projeto para abrir o app: esquema, domínio e padrão de caminho, numa plataforma. |
| Problema de deep link | `DeepLinkIssue` | Deep Links | Erro de configuração local que impede o sistema de entregar o link ao app. |
| DTD | `Dtd` | DTD | Dart Tooling Daemon: servidor JSON-RPC local que liga as ferramentas Dart de uma janela do IDE. |
| URI do DTD | `DtdUri` | DTD | Endereço WebSocket do DTD de uma janela do VS Code. |
| Serviço do DTD | `DtdService` | DTD | Conjunto de métodos registrados sob um nome (ex.: `FileSystem`, `ConnectedApp`, `Editor`). |
| Chamada de leitura | `ReadOnlyCall` | DTD | Chamada a um método do DTD cujo nome, sem o prefixo do serviço, começa com `get`, `list` ou `read`. |
| Preferência | `Preference` | Shared Preferences | Par chave/valor gravado pelo `shared_preferences` no app alvo, com tipo e API de origem (assíncrona ou legada). |
| Call stack | `CallStack` | Call Stack | Frames de um isolate pausado, do mais recente para o mais antigo. |
| Frame do stack | `StackFrameView` | Call Stack | Função, localização e variáveis de um nível do call stack. |
| Cadeia assíncrona | `asyncCausalFrames` | Call Stack | Call stack que segue as continuações de `await`, com marcadores de fronteira assíncrona. |
| Motivo da pausa | `PauseReason` | Call Stack | Por que o isolate parou: `breakpoint`, `exception`, `interrupted`, `start`, `exit` ou `postRequest`. |
| Ocupação do isolate | `IsolateLoad` | CPU Profiler | Fração, de 0 a 100 %, de um intervalo em que o isolate principal esteve executando, estimada pela contagem de amostras de CPU. |
| Visão geral | `SessionOverview` | Overview | Resumo somente leitura da sessão ativa, montado a partir dos eventos publicados pelas outras ferramentas. |
| Atividade recente | `ActivityItem` | Overview | Uma requisição terminada ou um log de nível aviso ou erro, com horário, rótulo e referência ao item de origem. |
| Requisição lenta | `slowRequest` | Overview | Transação HTTP com duração acima de 1 s. |
| Sinal do vínculo | `LinkHeartbeat` | Bridge | Resposta da extensão a um `bridge.ping`, com o horário de chegada e a latência de ida e volta. |
| Sessão recente | `RecentIdeSession` | Bridge | Sessão do IDE já encerrada nesta execução do Flask, com nome, pasta, início e fim. |
| Projeto do workspace | `WorkspaceProject` | Bridge | Pasta de workspace de uma janela vinculada, com o link dono, se é um projeto Flutter e se tem sessão do IDE em andamento. |
| Alvo da sessão | `SessionTarget` | Session | Dispositivo e plataforma onde o app da sessão roda, com as versões do Dart e do Flutter. |
| Requisição com erro | `isError` | Network | Transação `failed` ou `completed` com `statusCode ≥ 400`. |
| Cabeçalho sensível | `isSensitiveHeader` | Network | `Authorization`, `Proxy-Authorization`, `Cookie`, `Set-Cookie` ou `X-Api-Key`, sem diferenciar maiúsculas. |
| Posição dos detalhes | `DetailPlacement` | Network | Onde o painel de detalhes da transação aparece na tela de Requisições: embaixo da tabela (`Bottom`) ou à direita dela (`Right`). |
| Modo do menu lateral | `SidebarMode` | Session | Se o menu lateral mostra rótulos e cartões dos apps (`Expanded`) ou só ícones (`Collapsed`) ([SPEC-0039](../../specs/SPEC-0039-collapsible-sidebar.md)). |
| Seletor de apps | `AppPicker` | Session | Lista flutuante, aberta pelo cartão do app ativo no rodapé do menu lateral, onde o usuário escolhe a sessão ativa ou remove uma sessão encerrada ([SPEC-0040](../../specs/SPEC-0040-floating-app-picker.md)). |
| Base URL | `base_url` | Network | Esquema, host e porta da URL de uma transação, sem caminho, query, fragmento nem credenciais; a porta só aparece quando não é a padrão do esquema (SPEC-0036). |
| Gravação de log em disco | `LogFileSink` | Console | Arquivo local, ligado pelo usuário para uma sessão, que recebe cada entrada nova do console. |
| Faixa de nível | `LevelBand` | Console | Agrupamento dos níveis para a interface: `fine` (finest, finer, fine), `config`, `info`, `warning`, `severe` (severe, shout). |
| Frames mais lentos | `SlowestFrames` | Performance | Os 10 frames retidos de maior tempo total, do maior para o menor. |
| Build mais caro | `costliestBuild` | Performance | Evento de build de widget com maior duração própria na timeline de um frame. |
| Caminho de retenção | `RetainingPath` | Memory | Cadeia de referências de um objeto até uma raiz de GC, com o campo, índice ou chave de cada elo. |
| Primeiro dono | `firstRetainer` | Memory | Primeiro objeto do caminho de retenção, depois do próprio alvo, cuja classe não é interna da VM. |
| Versão do Flask | `AppVersion` | Update | Versão `MAJOR.MINOR.PATCH` do Flask, igual à do `Cargo.toml` e à tag `v<versão>` da release ([SPEC-0035](../../specs/SPEC-0035-about-and-self-update.md)). |
| Release publicada | `PublishedRelease` | Update | A release mais recente do repositório do Flask no GitHub: versão, URL do `Flask-<versão>.dmg` e o SHA-256 desse anexo. |
| Atualização | `Update` | Update | Estado da busca e da instalação de uma versão nova durante uma execução do Flask. |
| Configuração | `Setting` | Settings | Escolha do usuário sobre o comportamento do próprio Flask, gravada em `preferences.json`. Não confundir com `Preference`, que é do app inspecionado ([SPEC-0041](../../specs/SPEC-0041-settings-tab.md)). |
| Política de atualização | `UpdatePolicy` | Update | O que o Flask faz sozinho com versões novas: instala (`Automatic`), só avisa (`Notify`) ou nem busca (`Manual`) ([SPEC-0041](../../specs/SPEC-0041-settings-tab.md)). |
| Controle de execução | — | Session | Pause, resume, step, breakpoints e kill. **Exclusivo do VS Code.** O Flask nunca o exerce. |
