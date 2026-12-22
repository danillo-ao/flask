# SPEC-0022 — Visão geral da sessão

| Campo | Valor |
|---|---|
| Status | Proposta |
| Contexto | Overview |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0003, SPEC-0004, SPEC-0006, SPEC-0007, SPEC-0021 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) abre na tela "Visão geral": quatro indicadores (FPS médio, CPU, memória e requisições), uma lista de atividade recente que mistura requisições e logs, e um painel da conexão com o VS Code. Hoje o Flask abre direto no debug console e não há um lugar que resuma a sessão.

A visão geral não coleta nada: ela só lê o que as outras ferramentas já publicam. Por isso entra como um bounded context novo, `overview`, que depende apenas do `public.rs` dos outros contextos.

## 2. Objetivo

A primeira aba da navegação é "Visão geral". Para a sessão ativa, ela mostra o FPS médio e a estabilidade do último minuto, a ocupação de CPU atual e o pico, a memória atual dividida em heap Dart e o resto do processo, e a contagem de requisições com erros e lentas. Abaixo, as 20 atividades mais recentes (requisições terminadas e logs de aviso ou erro) e o estado da conexão com o VS Code. Clicar numa atividade abre a ferramenta dona dela com o item selecionado.

## 3. Fora de escopo

- Coletar dados próprios: nada aqui chama o VM Service.
- Configurar quais indicadores aparecem.
- "Gravar sessão" e um "Limpar" global, presentes no artefato: comportamentos ainda sem definição; ficam para spec própria.
- Ligar a gravação de network automaticamente (continua manual, SPEC-0004).

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Visão geral | `SessionOverview` | Resumo somente leitura da sessão ativa, montado a partir dos eventos publicados pelas outras ferramentas. |
| Atividade recente | `ActivityItem` | Uma requisição terminada ou um log de nível aviso ou erro, com horário, rótulo e referência ao item de origem. |
| Requisição lenta | `slowRequest` | Transação HTTP com duração acima de 1 s. |

## 5. Modelo de domínio

**Agregado `SessionOverview`** (por sessão)

- Campos: `fps` (média e desvio dos frames dos últimos 60 s), `cpu` (último `IsolateLoad` e pico), `memory` (última `MemorySample`), `requests` (`total`, `errors`, `slow`), `activity` (no máximo 20 `ActivityItem`, do mais novo ao mais antigo).
- Invariantes:
  - `errors` conta transações com status ≥ 400 ou que falharam sem resposta; `slow` conta transações com duração > 1 s. Uma transação conta uma vez em cada contador, mesmo que seja atualizada várias vezes.
  - A estabilidade do FPS é "estável" quando o desvio padrão dos FPS por segundo na janela é menor que 5 % da média; caso contrário "instável".
  - `activity` só aceita transações terminadas e logs com nível ≥ `warning`. Ao passar de 20, o mais antigo sai.
  - "Limpar" de uma ferramenta (`CaptureCleared`, `Cleared`) zera a parte correspondente: contadores de requisições ou atividades de log.
- Eventos de entrada (de `public.rs`): `FrameRecorded`, `IsolateLoadSampled`, `MemorySampled`, `TransactionUpserted`, `CaptureCleared`, `LogEntryAppended`, `Cleared`, `SessionDisconnected`.
- Evento emitido: `ToolFocusRequested(sessionId, tool, itemRef)`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Atualizar indicador | Evento de entrada da sessão ativa | Atualiza o campo correspondente do `SessionOverview` |
| Abrir atividade | Usuário clica numa atividade | `ToolFocusRequested`; a navegação troca para a ferramenta (Requisições ou Debug console) e ela seleciona o item |
| Abrir conexão no VS Code | Usuário clica "Abrir no VS Code" | `SourceLocationRequested` sem linha para a pasta do workspace da sessão (SPEC-0001) |
| Descartar | `SessionDisconnected` | Os indicadores congelam com o último valor e a interface marca "sessão encerrada" |

## 7. Contratos externos

Nenhum além dos eventos listados na seção 5. O contexto não tem gateway.

## 8. Interface

Primeira entrada da barra de navegação, "Visão geral", e aba inicial ao selecionar uma sessão.

- Linha de quatro cartões: **FPS médio** (valor e "estável/instável nos últimos 60 s"), **CPU** (valor atual e "pico de N% às HH:MM"), **Memória** (RSS e "Dart X MB · nativo Y MB", com nativo = RSS − heap), **Requisições** (total e "N erros · M lentas").
- Painel "Atividade recente": horário, etiqueta (método HTTP, `WARN` ou `ERRO`) e resumo de uma linha.
- Painel "Conexão com VS Code": estado, versão da extensão, projeto, último sinal (dados da [SPEC-0023](SPEC-0023-bridge-health-screen.md) quando implementada; antes dela, só estado e projeto) e o botão "Abrir no VS Code".

Estados por cartão: sem dados ("—" e "sem dados"), gravação de network pausada ("gravação pausada" no cartão de requisições), sessão encerrada (valores congelados e "sessão encerrada"). Sem VS Code conectado ou sem app, a tela mostra os estados vazios das SPEC-0001 e SPEC-0002, com os cartões em "—".

## 9. Requisitos não funcionais

- Atualizar o agregado a partir de um evento custa O(1); a média de FPS usa soma deslizante.
- A tela redesenha no máximo 4 vezes por segundo, mesmo com 120 frames/s chegando.

## 10. Critérios de aceite

- **CA-01** — Dados frames dos últimos 60 s cuja média é 59,2 FPS, então o cartão mostra 59.2.
- **CA-02** — Dados FPS por segundo com desvio menor que 5 % da média, então o cartão diz "estável"; com desvio maior, "instável".
- **CA-03** — Dada uma transação com status 500 atualizada três vezes, então o contador de erros é 1.
- **CA-04** — Dada uma transação de 1,2 s, então o contador de lentas aumenta em 1; uma de 1,0 s não conta.
- **CA-05** — Dado um log `info`, então ele não entra na atividade recente; um `warning` entra.
- **CA-06** — Dadas 21 atividades, então a lista tem 20 e a mais antiga saiu.
- **CA-07** — Dado `CaptureCleared`, então os contadores de requisições voltam a 0 e as atividades de requisição saem da lista.
- **CA-08** — Dada uma amostra com RSS 186 MB e heap 74 MB, então o cartão mostra "Dart 74 MB · nativo 112 MB".
- **CA-09** — Dado um clique numa atividade de requisição, então `ToolFocusRequested` é emitido com a ferramenta Requisições e o id da transação.
- **CA-10** — Dado `SessionDisconnected`, então os valores ficam congelados e a interface mostra "sessão encerrada".
- **CA-11** — Dado o contexto `overview`, então ele não importa `domain`, `application` nem `infrastructure` de outro contexto (verificado por teste de arquitetura).
