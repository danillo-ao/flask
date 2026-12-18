# SPEC-0004 — Inspetor de network

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Network |
| Criada em | 2026-12-18 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Inspecionar requisições HTTP de um app Flutter hoje exige um interceptor no código (ex.: no `dio`) ou um proxy com certificado. A biblioteca `dart:io` já tem um perfilador de HTTP acessível pelo VM Service, sem nenhuma mudança no app.

## 2. Objetivo

Com a gravação ligada, o Flask lista em tempo real as transações HTTP do isolate principal da sessão ativa, com método, URL, status, duração e tamanho, e mostra para cada uma cabeçalhos, corpos e linha do tempo das fases.

## 3. Fora de escopo

- Clientes que não usam `dart:io` `HttpClient` (`cupertino_http`, `cronet_http`, plataforma web). A interface explica essa limitação.
- WebSocket frames, gRPC, sockets crus (estatísticas de socket ficam para spec futura).
- Editar, repetir ou bloquear requisições.
- Exportar HAR.
- Outros isolates além do principal.

## 4. Termos novos

Nenhum. Usa: Transação HTTP, Gravação de network.

## 5. Modelo de domínio

**Entidade `HttpTransaction`**

- Campos: `id` (do VM), `method`, `uri`, `startTime: Micros`, `endTime?: Micros`, `status` ∈ {`pending`, `completed`, `failed`}, `statusCode?`, `requestHeaders`, `responseHeaders?`, `requestBody?: bytes`, `responseBody?: bytes`, `error?`, `events: List<(name, Micros)>`.
- Derivados: `duration = endTime - startTime`; `responseSize = responseBody.length` ou `content-length`.
- Invariantes: `endTime >= startTime`; `completed` exige `statusCode`; `failed` exige `error`.

**Agregado `NetworkCapture`** (um por sessão)

- Campos: `recording: bool`, `transactions` (ordenadas por `startTime`), `lastUpdate: Micros`.
- Limites: até **2 000** transações (descarta as mais antigas); corpos guardados até **1 MiB** cada, acima disso truncados com marca `truncated`.
- Invariante: atualizações de uma transação existente substituem campos, nunca criam duplicata.
- Eventos: `NetworkRecordingStarted`, `NetworkRecordingPaused`, `HttpTransactionUpserted`, `NetworkCaptureCleared`.

**Classificação de corpo** (domain service `BodyClassifier`): pelo `content-type`, decide entre `json` (exibido formatado), `text`, `image`, `binary`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Iniciar gravação | `SessionConnected` (ligada por padrão) ou usuário | Liga o perfilador HTTP no isolate |
| Atualizar transações | Timer de 1 s enquanto gravando | Busca o que mudou desde `lastUpdate` |
| Ver detalhes | Usuário seleciona uma transação | Busca cabeçalhos e corpos se ainda não carregados |
| Pausar gravação | Usuário | Para o timer; não desliga o perfilador do app |
| Limpar | Usuário | Limpa no Flask e no app |
| Reagir a hot restart | `MainIsolateChanged` | Religa o perfilador no novo isolate, mantém transações antigas |

## 7. Contratos externos

Extensões de serviço de `dart:io`, chamadas no isolate principal:

| Chamada | Uso |
|---|---|
| `ext.dart.io.httpEnableTimelineLogging` `{enabled: true}` | Liga o perfilador HTTP |
| `ext.dart.io.getHttpProfile` `{updatedSince: <micros>}` | Lista transações novas ou alteradas |
| `ext.dart.io.getHttpProfileRequest` `{id}` | Detalhes, cabeçalhos e corpos de uma transação |
| `ext.dart.io.clearHttpProfile` | Limpa o perfil no app |

Se `ext.dart.io.getHttpProfile` não estiver registrada no isolate, a ferramenta mostra "Network indisponível para este app" e não faz polling.

Ao desconectar a sessão, o Flask **não** desliga o perfilador (outro cliente como o DevTools pode estar usando).

## 8. Interface

- Tabela: método, URL (host + path), status (cor por faixa 2xx/3xx/4xx/5xx/falha), duração, tamanho, horário.
- Filtros: texto na URL, método, faixa de status.
- Painel de detalhe com abas: Geral, Cabeçalhos da requisição, Corpo da requisição, Cabeçalhos da resposta, Corpo da resposta, Fases (linha do tempo dos `events`).
- Botão de gravação (ligado/pausado) e "Limpar".
- Estado vazio gravando: "Aguardando requisições HTTP feitas com dart:io." com link explicando os clientes não suportados.

## 9. Requisitos não funcionais

- Do fim da requisição no app até a linha na tabela: até 1,5 s.
- O polling não sobrepõe chamadas: o próximo ciclo só começa após o anterior terminar.
- Tabela com 2 000 linhas rola a 60 fps.

## 10. Critérios de aceite

- **CA-01** — Dada uma sessão conectada, então `ext.dart.io.httpEnableTimelineLogging` é chamado com `enabled: true` no isolate principal.
- **CA-02** — Dado o `sample_app` fazendo `GET` que retorna 200, então em até 1,5 s aparece uma transação `completed` com `statusCode = 200`, método e URL corretos.
- **CA-03** — Dado um `POST` com corpo JSON, quando a transação é aberta, então o corpo da requisição aparece formatado como JSON.
- **CA-04** — Dada uma requisição para um host inexistente, então a transação fica `failed` com o erro.
- **CA-05** — Dada uma transação primeiro vista como `pending` e depois concluída, então existe uma única linha, atualizada.
- **CA-06** — Dado um corpo de 3 MiB, então é guardado 1 MiB e marcado como truncado.
- **CA-07** — Dadas 2 001 transações, então restam 2 000 e a mais antiga foi descartada.
- **CA-08** — Dado "Pausar", então nenhuma chamada a `getHttpProfile` acontece até retomar.
- **CA-09** — Dado um hot restart, então o perfilador é religado no novo isolate e as transações anteriores continuam visíveis.
- **CA-10** — Dado um app em que `ext.dart.io.getHttpProfile` não está registrada, então a ferramenta mostra "Network indisponível para este app".
- **CA-11** — Dado um polling que demora mais de 1 s, então não há duas chamadas `getHttpProfile` simultâneas.
