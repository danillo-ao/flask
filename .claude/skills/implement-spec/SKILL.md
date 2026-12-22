---
name: implement-spec
description: Implementa a próxima spec da pasta ./specs. Usa a primeira Aprovada ou Em implementação com dependências implementadas; se não houver, apresenta a próxima Proposta, pede aprovação ao usuário e só então implementa, seguindo as regras do CLAUDE.md. Para front-end usa as skills de design do projeto e o artefato de referência. Use quando o usuário digitar /implement-spec ou pedir para implementar a próxima spec.
---

# /implement-spec

Implementa a próxima spec da lista em `specs/`. Se o usuário passar um id (`/implement-spec 0008`), use essa spec no lugar da escolha automática, mas aplique as mesmas checagens.

As regras do [CLAUDE.md](../../../CLAUDE.md) e do [processo de specs](../../../docs/process/spec-driven-development.md) valem integralmente e vencem qualquer passo abaixo.

## 1. Escolher a spec

1. Leia `specs/README.md` (índice).
2. Uma spec é **elegível** quando todas as specs em "Depende de" estão `Implementada`. Respeite também a seção "Ordem sugerida de implementação" do índice: uma spec cujo spike ainda não foi feito não é elegível.
3. Escolha, nesta ordem:
   1. A elegível de menor número com status `Em implementação` ou `Aprovada`. Siga direto para o passo 5.
   2. Senão, a elegível de menor número com status `Proposta`. Siga para o passo 4 (aprovação).
   3. Senão, pare e informe ao usuário o que bloqueia cada spec restante (dependência pendente, spike).
   Nunca escolha `Rejeitada` ou `Substituída`.
4. **Aprovação de uma spec `Proposta`** (o CLAUDE.md proíbe implementar sem aprovação):
   1. Leia a spec inteira e confira o checklist de qualidade da seção 6 do [processo](../../../docs/process/spec-driven-development.md) (contexto, fora de escopo, glossário, modelo de domínio, CA numerados e testáveis, **nenhuma questão em aberto**).
   2. Mostre ao usuário: id e título, contexto, um resumo do comportamento em 3 a 5 linhas, a lista de CA, as dependências e qualquer item do checklist que não passou.
   3. Pergunte com `AskUserQuestion` se aprova a spec para implementação. Opções: "Aprovar e implementar" e "Não aprovar". Espere a resposta; nunca suponha aprovação, e aprovação de uma spec não vale para outra.
   4. Se aprovada: mude **apenas** a linha `Status` da spec para `Aprovada` e a coluna Status dela em `specs/README.md`, e siga para o passo 5.
   5. Se não aprovada: não mude nada, pergunte se o usuário quer seguir para a próxima `Proposta` elegível ou parar. Se o motivo for um ajuste no texto, lembre que a spec já está na `main` e não pode ser editada: o caminho é marcá-la `Rejeitada` e escrever uma spec nova; ofereça escrever essa spec nova (status `Proposta`) e pare.
5. Leia a spec escolhida inteira **e** todas as specs listadas em "Alterada por" (o comportamento vigente é a original mais as alterações, em ordem numérica), as specs de que ela depende, o [glossário](../../../docs/domain/ubiquitous-language.md) e os ADRs citados.
6. Diga ao usuário qual spec será implementada e por quê, em uma linha, e siga.

## 2. Planejar

- Liste os critérios de aceite (`CA-xx`) e, para cada um, onde o comportamento mora: `contexts/<contexto>/{domain,application,infrastructure,presentation}` ([arquitetura](../../../docs/architecture/clean-architecture.md)).
- Reaproveite o que já existe no contexto (gateways, parsers, painéis, `shared_kernel`). Outro contexto só via `public.rs`.
- Confira as invariantes do produto (CLAUDE.md, seção 3): nada de controle de execução no VM Service, nada de mudança no app inspecionado, bridge só em `127.0.0.1` com token, nenhum dado sai da máquina.
- Se a spec tiver lacuna ou contradição que impeça implementar, **pare**: não invente comportamento. Proponha uma spec nova (`Altera:`) com status `Proposta` e peça revisão.

## 3. Front-end (sempre que a spec tocar `presentation` ou UI)

Antes de escrever qualquer código de tela:

1. Leia o artefato de referência <https://claude.ai/artifact/GhxefXVXHDMeTLC3wRMCJS#page-dcb81aee8d83> com `mcp__claude-artifacts__read_artifact` (slug `GhxefXVXHDMeTLC3wRMCJS`) e localize a página/tela correspondente. Ele é a referência visual obrigatória ([ADR-0010](../../../docs/adr/0010-artefato-de-referencia-do-front-end.md)): layout, hierarquia, espaçamentos, estados e cópia partem dele.
2. Invoque, com a ferramenta Skill, as skills de design abaixo e aplique o que cada uma traz para a tela em questão:
   - `hallmark`
   - `impeccable`
   - `ui-ux-pro-max:ui-styling`
   - `emil:animate`
   - `emil:improve-animations`
   - `emil:find-animation-opportunities`
   - e as exigidas pelo [ADR-0009](../../../docs/adr/0009-skills-de-design-para-front-end.md) que não estejam na lista: `ui-ux-pro-max:ui-ux-pro-max`, `design-taste-frontend`, `emil-design-eng`.
3. Traduza as orientações para o stack do projeto (Rust + eframe/egui). Cores, tipografia e componentes ficam em `shared_kernel/theme.rs`; não espalhe valores soltos nos painéis.
4. Ícones só do Hugeicons, em `apps/flask/assets/icons/`, pelo enum `Icon` ([ADR-0008](../../../docs/adr/0008-icones-hugeicons.md)). Nada de emoji ou ícone desenhado à mão.
5. Animações: curtas, interrompíveis e com propósito (as skills `emil:*` decidem onde cabem e onde não). Respeite o que o artefato mostra.

## 4. Implementar e testar

- Domínio em Rust puro (só `std` e `shared_kernel`; sem `tokio`, `eframe`, I/O ou relógio).
- JSON-RPC do VM Service e API do VS Code só em `infrastructure`, convertidos para tipos de domínio na fronteira.
- Identificadores e comentários de código em inglês, com os nomes do glossário.
- Todo `CA-xx` tem pelo menos um teste cujo nome cita o id: `SPEC-NNNN CA-xx: ...`. Domínio: testes unitários `#[cfg(test)]`; aplicação/infraestrutura: testes de integração em `apps/flask/tests/` ([convenções](../../../docs/process/conventions.md)).
- Rode `cargo test` (e os testes da extensão, se ela mudou) até tudo passar. Para UI, rode o app e confira a tela contra o artefato.

## 5. Fechar

- Atualize **apenas** a linha `Status` da spec e a linha dela no índice `specs/README.md`: `Em implementação` se faltar CA, `Implementada` se todos os CA têm teste passando. Nenhuma outra edição em spec ou ADR mesclados.
- Sugira branch `spec/NNNN-slug` e commit em português no formato `feat(<contexto>): <resumo> [SPEC-NNNN]`. Só faça commit ou push se o usuário pedir.
- Relate: spec implementada, CA cobertos (e os que faltam), testes rodados, o que não foi verificado manualmente contra um app Flutter rodando de verdade.
