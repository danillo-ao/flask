# Clean Architecture no Flask

O código é organizado primeiro por **bounded context** (fatia vertical) e, dentro de cada contexto, pelas camadas da Clean Architecture. Decisão registrada em [ADR-0006](../adr/0006-clean-architecture-por-bounded-context.md).

## Camadas

```mermaid
flowchart TB
    P[presentation<br/>widgets, view models] --> A
    I[infrastructure<br/>vm_service, WebSocket, arquivos] --> A
    I --> D
    A[application<br/>casos de uso, portas, read models] --> D
    D[domain<br/>entidades, value objects, eventos, regras]
```

| Camada | Contém | Não contém |
|---|---|---|
| **domain** | Agregados, entidades, value objects, eventos de domínio, serviços de domínio, invariantes | I/O, Flutter, `package:vm_service`, relógio do sistema, estado global |
| **application** | Casos de uso (um por arquivo), **portas** (interfaces de gateway e repositório), read models (DTOs de consulta), orquestração de eventos | Detalhes de transporte, widgets |
| **infrastructure** | Adaptadores que implementam as portas: cliente do VM Service, servidor WebSocket da bridge, sistema de arquivos, relógio | Regras de negócio |
| **presentation** | Widgets Flutter, view models/controladores que chamam casos de uso e observam read models | Acesso direto à infraestrutura ou ao domínio |

## Regra de dependência

As dependências de código apontam sempre para dentro. A tabela abaixo é a lista completa do que cada camada pode importar.

| Camada | Pode importar |
|---|---|
| `domain` | `dart:core`, `dart:async`, `dart:collection`, `dart:math`, `dart:typed_data`, `dart:convert`; `shared_kernel/domain` |
| `application` | `domain` do próprio contexto; `shared_kernel`; `public.dart` de outros contextos |
| `infrastructure` | `application` e `domain` do próprio contexto; `shared_kernel`; pacotes externos (`vm_service`, `web_socket_channel`, `path_provider` etc.) |
| `presentation` | `application` do próprio contexto; `shared_kernel/presentation`; `package:flutter` |
| `bootstrap` | Tudo. É a raiz de composição: cria os adaptadores, injeta nos casos de uso, liga o barramento de eventos |

Proibições explícitas:

- `domain` nunca importa `package:flutter`, `dart:io` nem pacotes de terceiros.
- Nenhum contexto importa `domain/`, `application/` ou `infrastructure/` de outro contexto. A única porta de entrada é `contexts/<outro>/public.dart`.
- Tipos de `package:vm_service` nunca aparecem fora de `infrastructure`. O adaptador traduz para tipos do domínio (anticorruption layer).

## Estrutura de pastas do app

```
apps/flask_macos/
├── lib/
│   ├── main.dart                     # só chama bootstrap()
│   └── src/
│       ├── bootstrap/                # raiz de composição, DI, barramento de eventos
│       ├── shared_kernel/
│       │   ├── domain/               # SessionId, IsolateRef, Micros, Result, DomainEvent
│       │   └── presentation/         # tema, componentes visuais compartilhados
│       └── contexts/
│           ├── bridge/
│           ├── session/
│           ├── console/
│           ├── network/
│           ├── cpu_profiler/
│           ├── memory/
│           └── performance/
│               ├── public.dart       # eventos publicados e read models expostos
│               ├── domain/
│               │   ├── <agregado>.dart
│               │   ├── value_objects/
│               │   ├── events/
│               │   └── services/
│               ├── application/
│               │   ├── use_cases/
│               │   ├── ports/
│               │   └── read_models/
│               ├── infrastructure/
│               └── presentation/
├── test/                             # espelha lib/src
└── integration_test/                 # contra fixtures/sample_app
```

## Estrutura da extensão

```
extensions/vscode-flask-bridge/
└── src/
    ├── extension.ts            # composição: activate/deactivate
    ├── domain/                 # IdeDebugSession, regras de rastreamento
    ├── application/            # casos de uso: rastrear sessão, executar comando de IDE
    └── infrastructure/         # API vscode, DebugAdapterTracker, cliente WebSocket, leitura do bridge.json
```

## Comunicação entre contextos

- Contextos conversam por **eventos de domínio publicados** num barramento em memória (definido no `shared_kernel`, instanciado no `bootstrap`).
- Um evento publicado faz parte da **linguagem publicada** do contexto e é declarado em `public.dart`. Mudar o formato de um evento publicado exige spec.
- Chamadas síncronas entre contextos não existem. Se o contexto A precisa de um dado do contexto B, B publica um evento ou expõe um read model em `public.dart`.

## Tempo real

- O domínio modela estado; a camada de aplicação expõe `Stream`s de read models para a apresentação.
- Adaptadores de infraestrutura transformam streams do VM Service e da bridge em comandos e eventos de aplicação.
- Relógio e temporizadores são portas (`Clock`, `Ticker`) para que testes controlem o tempo.

## Como adicionar uma funcionalidade

1. Spec aprovada que diz em qual contexto ela vive.
2. Domínio primeiro: modelo e invariantes com testes unitários.
3. Caso de uso e portas na aplicação, testados com fakes.
4. Adaptador na infraestrutura, testado contra o `sample_app`.
5. Interface na apresentação.
6. Ligação no `bootstrap`.
