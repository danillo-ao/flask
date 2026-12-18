# ADR-0003 — Descoberta da sessão observando o DAP da extensão Dart

| Campo | Valor |
|---|---|
| Status | Proposta |
| Data | 2026-12-18 |
| Substitui | — |

## Contexto

Para anexar ao app sem tocar no código, o Flask precisa da URI do VM Service do processo. Quando o app é iniciado pelo VS Code, quem conhece essa URI é o debug adapter Dart, que fala DAP (Debug Adapter Protocol) com a extensão Dart-Code. O adapter do SDK Dart emite o evento DAP customizado `dart.debuggerUris`, cujo corpo contém `vmServiceUri` (já apontando para o DDS).

## Decisão

A extensão Flask Bridge registra um `DebugAdapterTracker` para o tipo de debug `dart` (`vscode.debug.registerDebugAdapterTrackerFactory`). O tracker:

- Observa o início e o fim de cada sessão (`onDidStartDebugSession`, `onDidTerminateDebugSession`, `onExit`).
- Lê o evento `dart.debuggerUris` em `onDidSendMessage` e extrai `vmServiceUri`.
- Não altera, bloqueia nem injeta mensagens DAP. Só observa.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Pedir ao usuário que cole a URI | Quebra o princípio "abrir e esquecer". Fica como funcionalidade futura de fallback |
| Varrer portas locais procurando VM Services | Lento, frágil, pode encontrar processos que não são do usuário |
| Ler a saída de `flutter run --machine` | Exige que o Flask inicie o app, tirando o controle do VS Code |
| Depender da API exportada da extensão Dart-Code | Não é API pública estável |

## Consequências

- Funciona para qualquer forma de iniciar o app pelo VS Code (launch e attach), em qualquer device, porque o `flutter` já faz o encaminhamento de portas para `127.0.0.1`.
- O Flask depende do nome e do formato do evento `dart.debuggerUris`. Isso precisa de um teste de integração contra a versão estável do SDK e é o primeiro risco técnico a validar (spike antes da implementação da SPEC-0001).
- Apps iniciados fora do VS Code não são detectados no MVP.
