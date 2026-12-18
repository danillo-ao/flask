# Visão do produto

## Problema

O desenvolvedor Flutter que usa o VS Code tem duas opções para inspecionar o app em execução:

1. O **Flutter DevTools**, que abre no navegador ou num painel embutido do VS Code, disputa espaço com o editor e perde o estado quando a aba é fechada.
2. Ferramentas que exigem **instrumentar o app** (adicionar um pacote, um interceptor de rede, um `NavigatorObserver`), o que suja o código de produção e não funciona em projetos de terceiros ou em branches antigas.

Falta uma ferramenta **nativa de desktop**, sempre aberta numa segunda tela, que acompanhe automaticamente cada sessão iniciada no VS Code sem tocar no código do app.

## Proposta

O Flask é um app macOS que:

- Detecta em tempo real, via VS Code, cada app Flutter iniciado em debug ou profile.
- Anexa ao processo desse app pelo Dart VM Service, sem instrumentação.
- Mostra console, network, CPU, memória e performance numa interface nativa, persistente e independente do editor.
- Devolve contexto ao VS Code (ex.: abrir no editor o arquivo e a linha de um frame de stack).

## Público

Desenvolvedores Flutter em macOS que usam o VS Code com a extensão Dart oficial. Nenhum outro IDE ou sistema operacional no MVP.

## Princípios de produto

1. **Zero instrumentação.** Se uma funcionalidade só é possível alterando o app, ela fica fora do Flask.
2. **Não intrusivo.** O Flask observa. Controle de execução (breakpoints, pause, step) é do VS Code. Ações que mudam o app (forçar GC, ligar overlay de performance) só acontecem por comando explícito do usuário.
3. **Abrir e esquecer.** Nenhuma configuração por projeto. Instalou a extensão, abriu o Flask, funcionou.
4. **Local e privado.** Sem conta, sem telemetria, sem rede além de `127.0.0.1` e do VM Service do app.

## Escopo do MVP

| Funcionalidade | Spec |
|---|---|
| Bridge VS Code ↔ Flask | [SPEC-0001](../../specs/SPEC-0001-ide-bridge.md) |
| Anexação à sessão de debug | [SPEC-0002](../../specs/SPEC-0002-debug-session-attachment.md) |
| Debug console | [SPEC-0003](../../specs/SPEC-0003-debug-console.md) |
| Inspetor de network | [SPEC-0004](../../specs/SPEC-0004-network-inspector.md) |
| CPU profiler | [SPEC-0005](../../specs/SPEC-0005-cpu-profiler.md) |
| Monitor de memória | [SPEC-0006](../../specs/SPEC-0006-memory-monitor.md) |
| Performance de frames | [SPEC-0007](../../specs/SPEC-0007-frame-performance.md) |

## Fora do MVP (candidatos a specs futuras)

- Widget inspector (árvore de widgets, seleção no app, propriedades).
- Análise de heap snapshot (retenção, caminhos até a raiz, detecção de leaks).
- Anexação manual colando uma URI de VM Service (apps iniciados fora do VS Code).
- Exportação e importação de gravações (perfil de CPU, HAR de network).
- Outros IDEs (Android Studio/IntelliJ) e outros sistemas (Windows, Linux).
- Inspeção de Flutter Web.

## Métricas de sucesso

- Do F5 no VS Code até a sessão aparecer conectada no Flask: menos de 2 segundos.
- Nenhuma configuração manual por projeto.
- O app inspecionado não perde mais que 5% de FPS em modo profile com o Flask conectado e sem gravação de CPU ativa.
