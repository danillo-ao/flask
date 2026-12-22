# SPEC-0027 — Exportar HAR e copiar requisição como cURL

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Network |
| Criada em | 2026-12-21 |
| Depende de | SPEC-0004 |
| Altera | SPEC-0004 (seções 3 e 8) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

A [SPEC-0004](SPEC-0004-network-inspector.md) deixa "Exportar HAR" fora de escopo. O artefato de referência do front-end ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)), tela "Requisições", tem o botão "Exportar HAR" e uma aba "cURL" nos detalhes da transação. Sem isso, reproduzir uma requisição fora do app ou anexá-la a um bug exige copiar campo por campo.

## 2. Objetivo

O usuário exporta as transações visíveis (respeitando os filtros) para um arquivo HAR 1.2 escolhido por ele, e copia qualquer transação como um comando `curl` pronto para colar no terminal. Os dois ficam só na máquina: o arquivo vai para o disco local e o cURL para a área de transferência.

## 3. Fora de escopo

- Importar HAR.
- Executar a requisição ou o cURL pelo Flask.
- Exportar outros formatos (Postman, Insomnia).
- Incluir corpos maiores que o limite de corpo já carregado (vão truncados, com a marca abaixo).

## 4. Termos novos

Nenhum. HAR e cURL são formatos externos.

## 5. Modelo de domínio

Funções puras no domínio:

- `to_har(transactions, creator) -> HarDocument`: uma entrada por transação, na ordem de `startTime`.
- `to_curl(transaction) -> String`.

Invariantes:

- Corpos textuais (UTF-8 válido) vão em `postData.text` e `content.text`; binários vão em base64 com `encoding: "base64"`.
- Um corpo truncado leva `comment: "truncated"` e o tamanho total em `content.size`.
- Transação sem resposta ainda (em andamento) vai com `response.status = 0` e `time = -1`.
- `to_curl` usa aspas simples, escapando `'` como `'\''`; inclui `-X` quando o método não é `GET`, um `-H` por cabeçalho da requisição na ordem recebida e `--data-binary` quando há corpo textual. Corpo binário vira o comentário `# corpo binário omitido` no fim.

Evento: `HarExported(sessionId, path, count)`.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Exportar HAR | Usuário clica "Exportar HAR" e escolhe o arquivo | Busca os detalhes ainda não carregados das transações filtradas, grava o HAR, emite `HarExported` |
| Copiar cURL | Usuário clica "Copiar" na aba cURL | Copia `to_curl` da transação selecionada |

## 7. Contratos externos

- Detalhes: `ext.dart.io.getHttpProfileRequest` (já usado pela SPEC-0004) para cada transação filtrada sem corpo carregado.
- Arquivo: HAR 1.2 (`log.version = "1.2"`, `log.creator = { name: "Flask", version }`), gravado num temporário e renomeado.

## 8. Interface

- Barra da tela: botão "Exportar HAR" ao lado de "Limpar". Desabilitado sem transações visíveis. Durante a exportação, "Exportando N de M…"; no fim, "HAR gravado em <caminho>" ou a falha.
- Detalhes da transação: nova aba "cURL" com o comando em fonte monoespaçada e o botão "Copiar" (vira "Copiado" por 2 s).

## 9. Requisitos não funcionais

- Exportar 2 000 transações não bloqueia a interface (roda fora da thread de UI) e grava o arquivo inteiro ou nenhum.
- No máximo 4 chamadas de detalhes simultâneas.

## 10. Critérios de aceite

- **CA-01** — Dadas 3 transações filtradas, então o HAR tem 3 entradas em ordem de início e `log.version = "1.2"`.
- **CA-02** — Dado um corpo JSON, então ele vai em `content.text`; dado um corpo binário, ele vai em base64 com `encoding: "base64"`.
- **CA-03** — Dado um corpo truncado, então a entrada tem `comment: "truncated"` e `content.size` com o tamanho total.
- **CA-04** — Dada uma transação em andamento, então ela sai com `response.status = 0` e `time = -1`.
- **CA-05** — Dada uma falha na gravação, então nenhum arquivo parcial fica no destino.
- **CA-06** — Dado `POST` com cabeçalho `Content-Type: application/json` e corpo `{"a":"it's"}`, então o cURL é `curl -X POST 'URL' -H 'Content-Type: application/json' --data-binary '{"a":"it'\''s"}'`.
- **CA-07** — Dado `GET` sem corpo, então o cURL não tem `-X` nem `--data-binary`.
- **CA-08** — Dado um corpo binário, então o cURL termina com `# corpo binário omitido`.
