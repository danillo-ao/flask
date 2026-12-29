# Clean Architecture no Flask

O código é organizado primeiro por **bounded context** (fatia vertical) e, dentro de cada contexto, pelas camadas da Clean Architecture. Decisão registrada em [ADR-0006](../adr/0006-clean-architecture-por-bounded-context.md).

## Camadas

```mermaid
flowchart TB
    P[presentation<br/>egui] --> A
    I[infrastructure<br/>VM Service, WebSocket, arquivos] --> A
    I --> D
    A[application<br/>casos de uso, portas, read models] --> D
    D[domain<br/>entidades, value objects, eventos, regras]
```

| Camada | Contém | Não contém |
|---|---|---|
| **domain** | Agregados, entidades, value objects, eventos de domínio, serviços de domínio, invariantes | I/O, `tokio`, `eframe`, protocolo do VM Service, relógio do sistema, estado global |
| **application** | Casos de uso (um por arquivo), **portas** (interfaces de gateway e repositório), read models (DTOs de consulta), orquestração de eventos | Detalhes de transporte, widgets |
| **infrastructure** | Adaptadores que implementam as portas: cliente do VM Service, servidor WebSocket da bridge, sistema de arquivos | Regras de negócio |
| **presentation** | Painéis `egui` que chamam casos de uso e leem read models | Acesso direto à infraestrutura ou ao domínio |

## Regra de dependência

As dependências de código apontam sempre para dentro. A tabela abaixo é a lista completa do que cada camada pode importar.

| Camada | Pode importar |
|---|---|
| `domain` | `std`; `shared_kernel`; `serde_json`, `regex` e `url` só para regras sobre texto |
| `application` | `domain` do próprio contexto; `shared_kernel`; `public` de outros contextos; `tokio` (tarefas e canais), `async-trait` |
| `infrastructure` | `application` e `domain` do próprio contexto; `shared_kernel`; crates externos (`tokio-tungstenite`, `base64`, `getrandom` etc.) |
| `presentation` | `application` e `domain` (tipos de leitura) do próprio contexto; `shared_kernel`; `eframe`/`egui` |
| `bootstrap` | Tudo. É a raiz de composição: cria os adaptadores, injeta nos casos de uso, liga o barramento de eventos |

Proibições explícitas:

- `domain` nunca importa `tokio`, `eframe` nem crates de I/O.
- Nenhum contexto importa `domain`, `application` ou `infrastructure` de outro contexto. A única porta de entrada é `contexts::<outro>::public`.
- O JSON do VM Service nunca aparece fora de `infrastructure` (e dos adaptadores finos que o recebem como `serde_json::Value` pela porta `VmChannel`). O adaptador traduz para tipos do domínio (anticorruption layer).

## Estrutura de pastas do app

```
apps/flask/
├── Cargo.toml
├── packaging/macos/              # Info.plist, build-dmg.sh (.app, assinatura, notarização, .dmg) e dmg-background.swift (fundo da janela de instalação)
├── src/
│   ├── main.rs                   # só chama bootstrap::run()
│   ├── lib.rs
│   ├── bootstrap/                # raiz de composição: adaptadores, injeção, janela
│   ├── shared_kernel/            # SessionId, IsolateRef, SourceLocation, Clock, EventBus
│   └── contexts/
│       ├── bridge/  session/  console/  network/   (cpu_profiler, memory, performance: specs futuras)
│       │   ├── public.rs         # eventos publicados e read models expostos
│       │   ├── domain.rs         # agregados, value objects, eventos, regras
│       │   ├── application.rs    # casos de uso, portas (traits), read models
│       │   ├── infrastructure.rs # adaptadores das portas
│       │   └── presentation.rs   # painel egui
│       └── mod.rs
└── tests/                        # integração: VM Service falso e bridge com WebSocket real
```

Um arquivo por camada enquanto ele couber numa leitura; quando uma camada crescer, vira um diretório com o mesmo nome (`domain/mod.rs`, `domain/<agregado>.rs`).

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

- Contextos conversam por **eventos de domínio publicados** num barramento em memória (`EventBus` no `shared_kernel`, instanciado no `bootstrap`). Cada contexto publica um `enum` de eventos; quem assina faz downcast para o `enum` do contexto que lhe interessa.
- Um evento publicado faz parte da **linguagem publicada** do contexto e é declarado em `public.rs`. Mudar o formato de um evento publicado exige spec.
- Chamadas síncronas entre contextos não existem. Se o contexto A precisa de um dado do contexto B, B publica um evento ou expõe um read model em `public.rs`.

## Tempo real

- O domínio modela estado; a camada de aplicação expõe read models (`view()`/`current()`), que a apresentação lê a cada quadro (repintura a cada 100 ms), sem canal de notificação.
- Adaptadores de infraestrutura transformam os streams do VM Service e da bridge em canais `tokio` e eventos de aplicação.
- O relógio de parede é a porta `Clock`; temporizadores usam `tokio::time` (testes de tempo curto usam intervalos pequenos injetados).

## Como adicionar uma funcionalidade

1. Spec aprovada que diz em qual contexto ela vive.
2. Domínio primeiro: modelo e invariantes com testes unitários.
3. Caso de uso e portas na aplicação, testados com fakes.
4. Adaptador na infraestrutura, testado contra um app Flutter rodando de verdade.
5. Interface na apresentação.
6. Ligação no `bootstrap`.
