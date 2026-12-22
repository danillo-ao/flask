# SPEC-0026 — Dispositivo e versões da sessão

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Session |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0001, SPEC-0002 |
| Altera | SPEC-0001 (seções 5, 7.3 e 7.4), SPEC-0002 (seção 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O cartão de sessão da [SPEC-0002](SPEC-0002-debug-session-attachment.md) mostra nome, pasta do projeto, modo de build, status, versão do protocolo do VM Service e isolates. O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) identifica cada app pelo dispositivo e sistema ("Pixel 8 · Android 15", "Chrome · Web") e mostra na barra de status as versões do Dart e do Flutter do app ("Dart 3.5 · Flutter 3.24"). Com dois apps iguais em dispositivos diferentes, hoje o usuário não distingue as sessões.

## 2. Objetivo

Cada sessão mostra o nome do dispositivo (quando o VS Code informa), o sistema operacional do alvo, a versão do Dart e a versão do Flutter. A barra de status mostra as versões do Dart e do Flutter da sessão ativa ao lado da versão do Flask.

## 3. Fora de escopo

- Versão do sistema operacional do dispositivo (o VM Service não informa; "Android 15" do artefato não é coberto).
- Trocar o dispositivo de uma sessão.
- Detectar o dispositivo de sessões que não vieram da bridge.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Alvo da sessão | `SessionTarget` | Dispositivo e plataforma onde o app da sessão roda, com as versões do Dart e do Flutter. |

## 5. Modelo de domínio

**Value object `SessionTarget`**: `deviceName?`, `operatingSystem?` (`android`, `ios`, `macos`, `linux`, `windows`, `fuchsia`), `dartVersion?`, `flutterVersion?`.

- Invariantes: cada campo é preenchido no máximo uma vez por sessão; valores vazios viram ausentes. `dartVersion` guarda só o número (`3.5.0`), sem o sufixo de canal e data.
- Evento: `SessionTargetResolved(sessionId, target)`, emitido quando o handshake termina e de novo se `flutterVersion` chegar depois.

**Entidade `IdeDebugSession`** (SPEC-0001) ganha `deviceName?`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Receber dispositivo | `session.started` com `deviceName` | Guarda em `IdeDebugSession` |
| Ler VM | Handshake da SPEC-0002 | `operatingSystem` e `dartVersion` de `getVM` |
| Ler Flutter | Serviço `flutterVersion` registrado (no handshake ou depois) | Chama o serviço e guarda `flutterVersion` |

## 7. Contratos externos

- SPEC-0001, seção 7.3: `session.started` ganha `deviceName?: string`. SPEC-0001, seção 7.4: cada item de `ide.listSessions` ganha `deviceName?`. A extensão lê `session.configuration.deviceName` da sessão `dart`; ausente, não envia o campo.
- `getVM`: campos `operatingSystem` e `version` (já chamado no handshake da SPEC-0002, sem chamada nova).
- Stream `Service`: evento `ServiceRegistered` com `service == 'flutterVersion'` traz o `method` a chamar. A chamada devolve `frameworkVersion`. Sem o serviço registrado (app iniciado sem a ferramenta `flutter`), `flutterVersion` fica ausente.

## 8. Interface

- Cartão da sessão (SPEC-0002, seção 8): a linha de baixo passa a ser "dispositivo · plataforma · modo" (por exemplo "Pixel 8 · android · debug"). Sem dispositivo, volta a "pasta · modo".
- Detalhes da sessão ativa: "Dart 3.5.0" e "Flutter 3.24.0".
- Barra de status: "Flask X · Dart Y · Flutter Z"; sem sessão ativa, só "Flask X"; versão desconhecida aparece como "—".

## 9. Requisitos não funcionais

- Nenhuma chamada nova atrasa o `SessionConnected`: o serviço `flutterVersion` é chamado depois dele.
- Timeout da chamada a `flutterVersion`: 5 s; falha deixa o campo ausente sem erro visível.

## 10. Critérios de aceite

- **CA-01** — Dado `session.started` com `deviceName: "Pixel 8"`, então o cartão da sessão mostra "Pixel 8".
- **CA-02** — Dada uma sessão do VS Code sem `configuration.deviceName`, então a extensão não envia o campo e o cartão mostra a pasta.
- **CA-03** — Dado `getVM` com `version: "3.5.0 (stable) (Tue Jul 30 …)"`, então `dartVersion` é `3.5.0`.
- **CA-04** — Dado `ServiceRegistered` de `flutterVersion` depois do handshake, então o Flask chama o método informado e a barra de status mostra a versão.
- **CA-05** — Dada uma sessão sem o serviço `flutterVersion`, então a barra mostra "Flutter —" e nenhum erro aparece.
- **CA-06** — Dado o handshake, então `SessionConnected` sai antes de qualquer chamada a `flutterVersion`.
- **CA-07** — Dado `ide.listSessions` depois de uma reconexão, então os itens trazem `deviceName` quando a sessão tinha.
