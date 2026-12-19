# SPEC-0016 — Inspetor de shared_preferences

| Campo | Valor |
|---|---|
| Status | Proposta |
| Contexto | Shared Preferences |
| Criada em | 2026-12-19 |
| Depende de | SPEC-0002 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Muitos apps guardam flags, tokens de onboarding e preferências com o pacote `shared_preferences`. Para reproduzir um estado, o desenvolvedor precisa ver e mudar esses valores sem reinstalar o app nem escrever código temporário. A partir da versão 2.3.0, o próprio pacote inclui uma classe de apoio para ferramentas, `SharedPreferencesDevToolsExtensionData`, que lê e escreve valores e responde por eventos `postEvent`.

O Flask não exige essa dependência: a tela só funciona se o app já usa `shared_preferences` ≥ 2.3.0.

## 2. Objetivo

Para a sessão ativa, o Flask lista as chaves gravadas pela API assíncrona (`SharedPreferencesAsync`) e pela legada (`SharedPreferences`), mostra o valor e o tipo de cada uma, e permite editar o valor (mantendo o tipo) ou remover a chave, sempre com confirmação.

## 3. Fora de escopo

- Criar chaves novas.
- Outros armazenamentos (Hive, SQLite, secure storage).
- Observar mudanças feitas pelo app em tempo real (a lista é relida sob demanda).
- Mudar o tipo de um valor.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Preferência | `Preference` | Par chave/valor gravado pelo `shared_preferences` no app alvo, com tipo e API de origem (assíncrona ou legada). |

## 5. Modelo de domínio

**Value object `PreferenceValue`**: `kind` ∈ {`int`, `double`, `bool`, `String`, `List<String>`} e o valor.

- Parse a partir do texto digitado: `int` exige inteiro; `double` exige número; `bool` aceita só `true`/`false`; `List<String>` exige um array JSON de strings. Texto inválido é recusado antes de qualquer chamada.

**Agregado `PreferenceStore`** (um por sessão)

- Campos: `available: bool`, `asyncKeys`, `legacyKeys`, `values: Map<(key, legacy), PreferenceValue>` (carregados sob demanda), `pending?: PreferenceChange`.
- Invariantes: no máximo uma escrita em andamento; uma edição mantém o `kind` do valor atual.
- Eventos: `PreferencesListed`, `PreferenceLoaded`, `PreferenceChanged`, `PreferenceRemoved`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Detectar suporte | `SessionConnected`, `MainIsolateChanged` | `available` conforme a biblioteca existir no isolate |
| Listar chaves | Usuário abre a tela ou clica "Atualizar" | `PreferencesListed` |
| Ver valor | Usuário seleciona chave | `PreferenceLoaded` |
| Editar valor | Usuário confirma | Escreve no app; relê o valor; `PreferenceChanged` |
| Remover chave | Usuário confirma | Remove no app; relista; `PreferenceRemoved` |

## 7. Contratos externos

Biblioteca: em `getIsolate(mainIsolate).libraries`, a de URI `package:shared_preferences/src/shared_preferences_devtools_extension_data.dart`. Ausente → `available = false`.

Chamadas por `evaluate(isolateId, libraryId, expression, disableBreakpoints: true)`; a resposta chega como evento no stream `Extension` (assinado na conexão):

| Expressão | Evento esperado | Dados |
|---|---|---|
| `SharedPreferencesDevToolsExtensionData().requestAllKeys()` | `shared_preferences.all_keys` | `asyncKeys`, `legacyKeys` |
| `SharedPreferencesDevToolsExtensionData().requestValue(<key>, <legacy>)` | `shared_preferences.value` | `value`, `kind` |
| `SharedPreferencesDevToolsExtensionData().requestValueChange(<key>, <serializedValue>, <kind>, <legacy>)` | `shared_preferences.value_changed` | `success` |
| `SharedPreferencesDevToolsExtensionData().requestRemoveKey(<key>, <legacy>)` | `shared_preferences.value_changed` | `success` |

Chaves e valores são inseridos na expressão como literais de string Dart escapados (`\`, `'`, `$`, quebras de linha). `serializedValue` é o JSON do valor. Sem evento em 5 s, a operação falha com timeout. **Premissa a validar antes da aprovação:** os nomes de métodos e eventos acima correspondem à versão estável do pacote; um teste contra o `sample_app` com `shared_preferences` confirma, e divergência é corrigida por spec nova antes da implementação.

## 8. Interface

- Lista de chaves com filtro de texto e separação "Assíncrona" / "Legada".
- Detalhe da chave: tipo, valor, botões "Editar" e "Remover".
- Edição: campo adequado ao tipo (número, switch para `bool`, editor JSON para lista); "Salvar" abre confirmação: "Isto altera os dados do app em execução."
- Remoção: confirmação com o nome da chave.
- Estados: indisponível ("Este app não usa shared_preferences 2.3.0 ou mais recente."); vazio ("Nenhuma preferência gravada."); erro com a mensagem.

## 9. Requisitos não funcionais

- Listar 1 000 chaves em menos de 500 ms com o app em simulador local.
- Texto do usuário nunca é inserido na expressão sem escape.

## 10. Critérios de aceite

- **CA-01** — Dado um isolate sem a biblioteca de apoio, então `available = false` e nenhum `evaluate` é feito.
- **CA-02** — Dado `requestAllKeys` respondido com `asyncKeys = ['a']`, `legacyKeys = ['b']`, então a lista mostra `a` em "Assíncrona" e `b` em "Legada".
- **CA-03** — Dado o texto `1.5` para uma preferência `int`, então a edição é recusada sem chamada ao VM Service.
- **CA-04** — Dado o texto `["x", 1]` para `List<String>`, então a edição é recusada.
- **CA-05** — Dada a chave `it's $x`, então a expressão contém o literal `'it\'s \$x'`.
- **CA-06** — Dada uma edição confirmada de `count` (`int`) para `3`, então `requestValueChange` é avaliado com `'count'`, `'3'`, `'int'` e, após `success = true`, o valor é relido.
- **CA-07** — Dada uma escrita em andamento, então uma segunda é recusada até a primeira terminar.
- **CA-08** — Dado nenhum evento em 5 s, então a operação termina com erro de timeout.
- **CA-09** — Dado o `sample_app` com uma preferência gravada, então ela aparece na lista e a remoção confirmada a tira da lista.
- **CA-10** — Dado o usuário cancelar a confirmação, então nenhum `evaluate` é feito.
