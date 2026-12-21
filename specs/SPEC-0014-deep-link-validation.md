# SPEC-0014 — Validação local de deep links

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Deep Links |
| Criada em | 2026-12-19 |
| Depende de | SPEC-0001 |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

Deep links (Android App Links e iOS Universal Links) falham em silêncio quando a configuração do projeto está errada: intent filter sem `autoVerify`, esquema `http` em vez de `https`, domínio associado sem o prefixo `applinks:`. O Flutter CLI já extrai essa configuração do projeto com `flutter analyze --android`/`--ios`, sem alterar o projeto.

A validação remota (baixar `assetlinks.json` e `apple-app-site-association` do domínio) enviaria o domínio do app para fora da máquina e não é coberta aqui: o invariante "nenhum dado do app inspecionado sai da máquina" a proíbe sem uma ADR própria.

## 2. Objetivo

Para o projeto da sessão ativa, o Flask lista os deep links declarados no Android (por variante de build) e no iOS (por configuração), com domínio, esquema e caminho, e aponta os erros de configuração local de cada um. O usuário roda a análise de novo depois de corrigir o projeto.

## 3. Fora de escopo

- Validação remota de arquivos de associação de domínio.
- Abrir um deep link no dispositivo ou simulador.
- Editar o `AndroidManifest.xml` ou as entitlements pelo Flask.
- Projetos sem pasta `android/` ou `ios/` (a plataforma ausente simplesmente não aparece).

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Deep link | `DeepLink` | URL declarada pelo projeto para abrir o app: esquema, domínio e padrão de caminho, numa plataforma. |
| Problema de deep link | `DeepLinkIssue` | Erro de configuração local que impede o sistema de entregar o link ao app. |

## 5. Modelo de domínio

**Value object `DeepLink`**: `platform` ∈ {`android`, `ios`}, `variant` (variante Android ou configuração iOS), `scheme`, `host`, `pathPattern` (`*` quando não declarado), `autoVerify: bool?` (só Android).

**Domain service `DeepLinkRules`**:

| Regra | Plataforma | Condição |
|---|---|---|
| `not-https` | android | `scheme` é `http` |
| `missing-autoverify` | android | intent filter com `http`/`https` sem `autoVerify="true"` |
| `missing-browsable` | android | intent filter sem categoria `BROWSABLE` ou sem `DEFAULT` |
| `missing-applinks-prefix` | ios | domínio associado sem prefixo `applinks:` |
| `no-team-id` | ios | sem `teamIdentifier` nas configurações extraídas |
| `wildcard-host` | ambas | `host` começa com `*.` (aviso: só cobre subdomínios, não o domínio raiz) |

**Agregado `DeepLinkReport`** (um por projeto): `links`, `issues: Map<DeepLink, List<DeepLinkIssue>>`, `variants`, `generatedAt`. Invariante: um relatório vem de uma única execução de análise; nada de uma execução anterior se mistura.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Listar variantes | Usuário abre a tela com sessão ativa | Lê variantes Android e opções iOS |
| Analisar | Usuário escolhe variante/configuração e clica "Analisar" | Extrai configurações, aplica regras, monta `DeepLinkReport` |
| Ver problema | Usuário seleciona link | Mostra problemas e a correção recomendada em texto |

## 7. Contratos externos

Pasta do projeto: `workspaceFolder` da sessão (SPEC-0001).

Executável: `flutterRoot` de `<workspaceFolder>/.dart_tool/package_config.json` + `/bin/flutter`. Sem `flutterRoot`, a tela mostra "SDK do Flutter não encontrado; rode `flutter pub get` no projeto".

| Comando | Uso |
|---|---|
| `flutter analyze --android --list-build-variants` | Variantes Android (JSON na saída) |
| `flutter analyze --android --output-app-link-settings --build-variant=<v>` | Imprime o caminho de um JSON com `deeplinkingFlagEnabled`, `deeplinks` (`scheme`, `host`, `path`, `intentFilterCheck`) e `applicationId` |
| `flutter analyze --ios --list-build-options` | Configurações e targets iOS |
| `flutter analyze --ios --output-universal-link-settings --configuration=<c> --target=<t>` | Imprime o caminho de um JSON com `bundleIdentifier`, `teamIdentifier` e `associatedDomains` |

Cada comando roda com o diretório de trabalho na pasta do projeto, sem shell, com timeout de 120 s. Saída fora do formato esperado vira erro com as últimas 20 linhas de stderr. Os comandos só leem o projeto; o Flask não grava nada nele.

## 8. Interface

- Abas Android e iOS; seletor de variante ou configuração; botão "Analisar".
- Tabela: domínio, esquema, caminho, variante, ícone de status (ok, aviso, erro).
- Painel do link selecionado: problemas com explicação e o trecho a corrigir (ex.: `android:autoVerify="true"` no `<intent-filter>`).
- Aviso fixo: "Só a configuração do projeto é verificada. Os arquivos de associação no seu domínio não são consultados."
- Estados: sem sessão ("Abra um app pelo VS Code para escolher o projeto."); rodando ("Analisando o projeto… isso pode levar um minuto na primeira vez."); erro (saída do comando); sem links ("Nenhum deep link declarado.").

## 9. Requisitos não funcionais

- Cancelar a análise mata o processo filho.
- Nenhuma requisição de rede é feita pelo Flask nesta tela.

## 10. Critérios de aceite

- **CA-01** — Dado um link Android com `scheme = http`, então há um problema `not-https`.
- **CA-02** — Dado `intentFilterCheck` sem `autoVerify`, então há `missing-autoverify`.
- **CA-03** — Dado `associatedDomains = ["example.com"]`, então há `missing-applinks-prefix`.
- **CA-04** — Dado `associatedDomains = ["applinks:example.com"]` e `teamIdentifier` presente, então o link iOS não tem problemas.
- **CA-05** — Dado `host = "*.example.com"`, então há um aviso `wildcard-host`.
- **CA-06** — Dado `package_config.json` sem `flutterRoot`, então nenhum processo é iniciado e a tela mostra "SDK do Flutter não encontrado".
- **CA-07** — Dado um comando que não termina em 120 s, então o processo é morto e a análise termina com erro de timeout.
- **CA-08** — Dada a análise da variante `debug`, então o comando é `flutter analyze --android --output-app-link-settings --build-variant=debug` no diretório do projeto.
- **CA-09** — Dado o `sample_app` com um intent filter de exemplo, então a aba Android lista o domínio declarado.
- **CA-10** — Dada qualquer análise, então nenhuma conexão de rede é aberta pelo processo do Flask.
