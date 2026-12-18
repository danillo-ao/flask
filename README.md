# Flask

**Flask** é um debugger desktop para apps Flutter, inicialmente para **macOS**. Ele se conecta em tempo real ao **VS Code** e inspeciona o processo do app que está rodando (console, network, CPU, memória, performance) **sem exigir nenhuma alteração no código do app**.

> **Estado atual:** concepção. O repositório contém só a definição do produto, a arquitetura, as regras e as specs. Nenhum código foi escrito ainda.

## Como funciona

```mermaid
flowchart LR
    subgraph IDE[VS Code]
        DC[Extensão Dart/Flutter]
        EXT[Extensão Flask Bridge]
    end
    DA[Debug adapter Dart / flutter run]
    APP[App Flutter<br/>debug ou profile]
    FLASK[Flask.app<br/>macOS]

    DC -- DAP --> DA
    DA -- inicia e anexa --> APP
    EXT -. observa mensagens DAP .-> DC
    EXT -- WebSocket JSON-RPC<br/>127.0.0.1 + token --> FLASK
    FLASK -- Dart VM Service<br/>via DDS --> APP
```

1. O desenvolvedor roda o app pelo VS Code como sempre (F5).
2. A extensão **Flask Bridge** observa a sessão de debug e captura a URI do **Dart VM Service** que o debug adapter publica.
3. A extensão envia essa URI ao Flask por um canal local autenticado.
4. O Flask se conecta ao VM Service (o mesmo protocolo que o DevTools usa) e passa a coletar dados do processo.

O app não importa nenhum pacote do Flask, não é recompilado e não sabe que o Flask existe. O vínculo é com o **processo em execução**.

## Princípios

| Princípio | Significado |
|---|---|
| Zero instrumentação | Nada é adicionado ao código ou às dependências do app inspecionado. |
| Observador não intrusivo | O Flask nunca pausa, retoma, faz step nem gerencia breakpoints. O controle de execução é do VS Code. |
| Tempo real | Sessões aparecem e somem no Flask conforme são iniciadas e encerradas no VS Code. |
| Local | Nenhum dado sai da máquina. Não há telemetria nem servidor remoto. |
| Spec antes de código | Todo comportamento nasce de uma spec aprovada. Specs são imutáveis. |

## Limitações conhecidas

- Funciona apenas com apps em modo **debug** ou **profile**. Em release não existe VM Service.
- O inspetor de network enxerga tráfego feito por `dart:io` (`HttpClient`, `package:http` com `IOClient`, `dio` com adapter padrão). Clientes nativos (`cupertino_http`, `cronet_http`) e Flutter Web não são capturados.
- A sessão precisa ser iniciada pelo VS Code com a extensão Dart oficial (Dart-Code).

## Documentação

| Documento | Conteúdo |
|---|---|
| [docs/product/vision.md](docs/product/vision.md) | Problema, público, escopo do MVP e roadmap |
| [docs/architecture/overview.md](docs/architecture/overview.md) | Visão de sistema, componentes e fluxos |
| [docs/architecture/clean-architecture.md](docs/architecture/clean-architecture.md) | Camadas, regra de dependência e estrutura de pastas |
| [docs/domain/bounded-contexts.md](docs/domain/bounded-contexts.md) | Bounded contexts e mapa de contextos |
| [docs/domain/ubiquitous-language.md](docs/domain/ubiquitous-language.md) | Glossário da linguagem ubíqua |
| [docs/process/spec-driven-development.md](docs/process/spec-driven-development.md) | Processo de specs e regra de imutabilidade |
| [docs/process/conventions.md](docs/process/conventions.md) | Convenções de código, testes, commits e branches |
| [docs/adr/](docs/adr/README.md) | Registro de decisões de arquitetura |
| [specs/](specs/README.md) | Índice e status das specs |

## Estrutura do repositório (planejada)

```
flask/
├── apps/flask/                  # app desktop em Rust (macOS), empacotado em .dmg
├── extensions/vscode-flask-bridge/  # extensão do VS Code (TypeScript)
├── fixtures/sample_app/         # app Flutter usado nos testes de integração
├── specs/                       # specs (fonte da verdade do comportamento)
└── docs/                        # produto, arquitetura, domínio, processo, ADRs
```

## Contribuindo

Leia [docs/process/spec-driven-development.md](docs/process/spec-driven-development.md) antes de abrir qualquer PR. Nenhuma mudança de comportamento entra sem uma spec aprovada.
