# ADR-0002 — App em Flutter para macOS e extensão do VS Code em TypeScript

| Campo | Valor |
|---|---|
| Status | Substituída por ADR-0007 |
| Data | 2026-12-18 |
| Substitui | — |

## Contexto

O Flask precisa (1) ser um executável nativo de macOS, (2) falar o protocolo do Dart VM Service com cobertura completa e (3) ter uma extensão no VS Code. O público já domina Dart e Flutter.

## Decisão

- **Flask.app** em **Flutter desktop (macOS)**, linguagem Dart.
- Comunicação com o VM Service pelo pacote oficial **`package:vm_service`**, mantido pelo time do Dart e usado pelo DevTools.
- **Extensão Flask Bridge** em **TypeScript**, única linguagem suportada de forma completa pela API de extensões do VS Code.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| SwiftUI nativo | Reimplementar o cliente do VM Service em Swift e mantê-lo em dia com o protocolo, sem ganho para o usuário |
| Electron / Tauri com o DevTools embutido | Interface web dentro de casca, é o que o produto quer substituir; Electron pesa centenas de MB |
| Extensão do VS Code apenas (webview) | Não atende o requisito de app executável independente do editor |

## Consequências

- O cliente do VM Service vem pronto e tipado; o domínio pode ser Dart puro e testado sem Flutter.
- O time escreve em duas linguagens (Dart e TypeScript). A extensão fica pequena de propósito: só observa sessões e executa comandos de IDE.
- O Flask em si é um app Flutter, então o próprio time pode usar o Flask para depurar o Flask.
- Portar para Windows e Linux no futuro reaproveita quase todo o código.
