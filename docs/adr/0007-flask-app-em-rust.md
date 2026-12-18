# ADR-0007 — Flask.app em Rust

| Campo | Valor |
|---|---|
| Status | Aceita |
| Data | 2026-12-18 |
| Substitui | ADR-0002 (apenas a parte do Flask.app; a extensão TypeScript continua) |

## Contexto

O [ADR-0002](0002-stack-flutter-macos-e-extensao-typescript.md) escolheu Flutter para o Flask.app principalmente para reaproveitar o `package:vm_service`. O Flask é uma ferramenta de desenvolvedor que precisa ser **instalada no macOS**: um `.app` pequeno, assinado e notarizado, dentro de um `.dmg` ([ADR-0005](0005-distribuicao-sem-app-sandbox.md)). Nada no produto exige o framework Flutter: o app inspecionado é Flutter, o inspetor não precisa ser. Um binário Rust nativo dá um instalador menor, inicialização rápida, sem runtime do Flutter/Dart embutido e um único binário para o servidor da bridge, o cliente do VM Service e a interface.

## Decisão

- **Flask.app** passa a ser uma aplicação **Rust** (workspace Cargo), empacotada como `.app` e distribuída em `.dmg` assinado com Developer ID e notarizado (`cargo-packager` ou equivalente, a confirmar na primeira spec de empacotamento).
- **Cliente do VM Service** próprio, em Rust (`tokio` + `tokio-tungstenite` + `serde_json`), na camada `infrastructure`. Ele expõe **somente** os métodos de leitura e extensões que as specs permitem (SPEC-0002, seção 7), de modo que um método de controle de execução não pode ser chamado por construção, e não só por convenção.
- **Servidor da bridge** (SPEC-0001) no mesmo processo, em `tokio-tungstenite`, escutando só em `127.0.0.1` com token.
- **Interface** em **`egui`/`eframe`** (Rust puro, um binário, tabelas e listas grandes sem custo extra). É a parte mais reversível da decisão: como `presentation` só fala com `application`, trocar de toolkit não toca domínio nem infraestrutura.
- **Extensão Flask Bridge** continua em **TypeScript**, sem mudança.
- As **specs 0001 a 0007 não mudam**: o comportamento observável é o mesmo. A reescrita porta os testes mantendo o id (`SPEC-0004 CA-03: ...`).

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Manter Flutter e só empacotar em `.dmg` | Funciona, mas mantém o runtime do Flutter e a dependência de Dart para uma ferramenta que não precisa deles |
| Núcleo Rust + interface SwiftUI | Visual 100% nativo, porém duas linguagens no app e uma ponte FFI; fica como saída se `egui` não atender em acessibilidade ou aparência |
| Tauri | Interface web numa casca, o que o produto quer evitar (ver ADR-0002) |
| `iced` / `slint` / `gpui` | Viáveis; `egui` ganha pela simplicidade em tabelas densas. Reavaliar na primeira spec de interface |

## Consequências

- Não existe cliente oficial do VM Service em Rust: o protocolo JSON-RPC é pequeno, mas o tipado e o acompanhamento de versões do SDK passam a ser nossos. Os testes de integração contra `fixtures/sample_app` ficam ainda mais importantes.
- `egui` não é a UI nativa do macOS e tem suporte de acessibilidade limitado; é o principal risco da decisão.
- O Flask deixa de poder ser depurado com o próprio Flask (ponto do ADR-0002 que se perde).
- Perde-se a vantagem de portar quase tudo para Windows/Linux via Flutter; em Rust a base é portátil, só o empacotamento muda.
- A atualização automática (ADR-0005) continua pendente; Sparkle segue possível via binding ou helper.
- Trabalho que decorre desta ADR, depois de aceita, cada um em PR próprio: atualizar `CLAUDE.md`, `docs/architecture/*` e `docs/process/conventions.md` (domínio "Rust puro", `public.rs` no lugar de `public.dart`, `cargo test`/`clippy`/`fmt`); ajustar o `Makefile`; portar `apps/flask_macos` (SPEC-0002 a 0004 já implementadas) para o workspace Rust e remover o app Flutter. O `fixtures/sample_app` continua Flutter, é o app inspecionado.
- Quando esta ADR for aceita, o status do ADR-0002 muda para `Substituída por ADR-0007`.
