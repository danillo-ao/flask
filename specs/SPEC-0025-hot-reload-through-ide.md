# SPEC-0025 — Hot reload e hot restart pelo VS Code

| Campo | Valor |
|---|---|
| Status | Proposta |
| Contexto | Bridge |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0001, SPEC-0002 |
| Altera | SPEC-0001 (seções 3 e 7.4), SPEC-0002 (seção 3) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A [SPEC-0002](SPEC-0002-debug-session-attachment.md) deixa fora de escopo "hot reload e hot restart disparados pelo Flask", e a lista proibida dela inclui `reloadSources`. O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) tem um botão "Hot reload" na barra do Flutter Inspector e a ação "Hot reload pelo painel" na tela da bridge: o usuário ajusta um widget no editor e recarrega sem sair do Flask.

Esta spec permite isso **sem** tocar no VM Service: o Flask pede ao VS Code, pela bridge, que faça o hot reload da sessão. O VS Code repassa ao adapter DAP, que é dono da sessão. `reloadSources` continua proibido para o Flask. A [SPEC-0001](SPEC-0001-ide-bridge.md), seção 3, proibia "qualquer escrita de mensagens DAP"; esta spec abre uma exceção restrita às duas requisições customizadas abaixo.

## 2. Objetivo

Com uma sessão ativa vinda do VS Code, o Flask oferece "Hot reload" e "Hot restart". O clique faz o VS Code executar a ação na sessão certa, como o atalho do editor faria. O Flask mostra o resultado e as ferramentas reagem ao reload pelos eventos que já observam.

## 3. Fora de escopo

- Chamar `reloadSources` ou qualquer outro método proibido no VM Service.
- Hot reload automático ao salvar (é do VS Code).
- Recarregar sessões que não vieram da bridge.
- Qualquer outra requisição DAP além de `hotReload` e `hotRestart`.

## 4. Termos novos

Nenhum. "Hot reload" e "hot restart" já são usados pela SPEC-0002 no sentido do Flutter.

## 5. Modelo de domínio

**Entidade `IdeDebugSession`** (SPEC-0001) ganha `reloadInFlight: bool`.

- Invariantes: no máximo uma ação de reload ou restart por sessão ao mesmo tempo; um segundo pedido enquanto há um em andamento é ignorado.
- Eventos: `IdeReloadRequested(sessionId, kind)`, `IdeReloadFinished(sessionId, kind, ok, message?)`, com `kind` ∈ {`reload`, `restart`}.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Pedir hot reload | Usuário clica "Hot reload" | `IdeReloadRequested`; `ide.hotReload` no link dono da sessão |
| Pedir hot restart | Usuário clica "Hot restart" | `IdeReloadRequested`; `ide.hotRestart` no link dono |
| Concluir | Resposta da extensão ou timeout | `IdeReloadFinished` |

## 7. Contratos externos

Acréscimo à SPEC-0001, seção 7.4:

| Método | Tipo | Parâmetros | Resposta |
|---|---|---|---|
| `ide.hotReload` | requisição | `sessionId` | `{}` ou erro `-32030` (sessão desconhecida) / `-32031` (falha do adapter, com `message`) |
| `ide.hotRestart` | requisição | `sessionId` | idem |

Extensão: localiza a `vscode.DebugSession` pelo `sessionId` e chama `session.customRequest('hotReload')` ou `session.customRequest('hotRestart')`. Nenhuma outra requisição DAP é enviada.

Timeout no Flask: 30 s.

**Premissa a validar antes da aprovação:** o adapter DAP do Flutter no SDK estável aceita as requisições customizadas `hotReload` e `hotRestart` tanto em `launch` quanto em `attach`. Um spike com `fixtures/sample_app` confirma; se falhar, esta spec é rejeitada e substituída.

## 8. Interface

- Barra do Flutter Inspector: botão "Hot reload" com o ícone de raio; menu ao lado com "Hot restart".
- Enquanto a ação corre: botão desabilitado com indicador de carregamento.
- Resultado: aviso curto "Hot reload concluído" ou a mensagem de erro do adapter.
- Sessão sem link (link fechado) ou em `profile`: botões desabilitados com a dica "Disponível só com o VS Code conectado." ou "Hot reload só funciona em debug."

## 9. Requisitos não funcionais

- O pedido sai do Flask em menos de 50 ms depois do clique.
- A falha do reload não afeta a sessão de debug nem o link.

## 10. Critérios de aceite

- **CA-01** — Dada uma sessão ativa do link L, quando o usuário clica "Hot reload", então o Flask envia `ide.hotReload` com o `sessionId` só para L.
- **CA-02** — Dado um pedido em andamento, quando o usuário clica de novo, então nenhum segundo pedido é enviado.
- **CA-03** — Dada a extensão recebendo `ide.hotReload`, então ela chama `customRequest('hotReload')` na sessão certa e em nenhuma outra.
- **CA-04** — Dado um `sessionId` desconhecido, então a extensão responde `-32030`.
- **CA-05** — Dado o adapter recusando a requisição, então a extensão responde `-32031` com a mensagem e o Flask a mostra.
- **CA-06** — Dado um pedido sem resposta em 30 s, então `IdeReloadFinished` sai com `ok = false` e os botões voltam.
- **CA-07** — Dado um ciclo completo com hot reload e hot restart pelo Flask, então nenhum método da lista proibida da SPEC-0002 (incluindo `reloadSources`) aparece no tráfego do Flask com o VM Service.
- **CA-08** — Dada uma sessão em `profile`, então os botões ficam desabilitados.
