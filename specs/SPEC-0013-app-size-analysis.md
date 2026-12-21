# SPEC-0013 — Análise de tamanho do app

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | App Size |
| Criada em | 2026-12-19 |
| Depende de | — |
| Altera | — |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O tamanho do app instalado pesa em download e retenção. O Flutter gera, com `flutter build <alvo> --analyze-size`, um arquivo JSON com o tamanho de cada parte do pacote (código Dart por biblioteca e classe, assets, binários nativos). Ler esse JSON na mão é inviável; o desenvolvedor precisa navegar nele e comparar duas versões.

Esta ferramenta não usa sessão de debug nem VM Service: trabalha só sobre arquivos que o usuário já gerou. Ela não exige mudança no build do app; o usuário decide quando rodar `--analyze-size`.

## 2. Objetivo

O usuário abre um arquivo de análise de tamanho e vê o tamanho total, um treemap e uma árvore ordenada por tamanho, com navegação para dentro de cada nó. Abrindo dois arquivos (antigo e novo), vê a diferença por nó: o que cresceu, diminuiu, apareceu ou sumiu.

## 3. Fora de escopo

- Rodar o `flutter build` pelo Flask.
- Perfis de snapshot V8 (`--write-v8-snapshot-profile-to`) e árvore de dominadores.
- Persistir os arquivos abertos entre execuções do Flask.
- Tamanho comprimido para download por loja.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Análise de tamanho | `SizeAnalysis` | Árvore de tamanhos de um pacote do app, lida de um arquivo gerado com `--analyze-size`. |
| Nó de tamanho | `SizeNode` | Parte do pacote com nome, tamanho em bytes e filhos. |
| Diferença de tamanho | `SizeDiff` | Comparação nó a nó entre duas análises de tamanho. |

## 5. Modelo de domínio

**Value object `SizeNode`**: `name`, `bytes: u64`, `children: List<SizeNode>`. `bytes` de um nó com filhos é a soma dos filhos quando o arquivo não informa valor próprio; quando informa, prevalece o informado.

**Agregado `SizeAnalysis`**: `fileName`, `kind` (valor de `type` no arquivo, ex.: `apk`, `aab`, `ios`, `macos`, ou `desconhecido`), `root: SizeNode`.

- Invariante: nomes de irmãos são únicos; irmãos repetidos no arquivo são fundidos somando os bytes.

**Domain service `SizeDiffer`**: dado `old` e `new`, produz `SizeDiff` com a mesma forma da união das duas árvores, casando nós pelo caminho de nomes. Cada nó: `oldBytes`, `newBytes`, `delta = newBytes − oldBytes`, `status` ∈ {`added`, `removed`, `grown`, `shrunk`, `unchanged`}.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Abrir análise | Usuário escolhe um arquivo no diálogo do sistema ou arrasta para a tela | `SizeAnalysis` carregada |
| Comparar | Usuário escolhe arquivo antigo e novo | `SizeDiff` calculado |
| Navegar | Usuário clica num nó do treemap ou da árvore | Foco no nó; caminho (breadcrumb) atualizado |
| Fechar | Usuário | Descarta a análise da memória |

## 7. Contratos externos

Formato de entrada (JSON gerado por `--analyze-size`): objeto raiz com `n` (nome), `value` opcional (bytes), `children` opcional (lista de nós com os mesmos campos) e `type` opcional na raiz. Outros campos (por exemplo `precompiler-trace`) são ignorados.

Arquivo que não é JSON, ou cuja raiz não tem `n`, é recusado com "Arquivo não é uma análise de tamanho do Flutter". Arquivos acima de 200 MiB são recusados.

Leitura somente local; nenhum dado sai da máquina.

## 8. Interface

- Tela "App Size" disponível sem sessão conectada.
- Vazio: "Gere um arquivo com `flutter build <alvo> --analyze-size` e abra aqui." e botão "Abrir arquivo…".
- Com uma análise: total no topo, treemap (área proporcional a bytes, rótulo com nome e tamanho) e árvore ordenada por tamanho decrescente com coluna de percentual do pai e do total.
- Comparação: seletor "Antigo" e "Novo"; total com delta; treemap colorido por delta (cresceu, diminuiu, sem mudança) e árvore com colunas antigo, novo e delta, ordenada por |delta|; filtros "Só mudanças" e por status.
- Carregando: progresso ao ler arquivos grandes. Erro: mensagem de recusa.

## 9. Requisitos não funcionais

- Arquivo de 50 MiB lido e exibido em menos de 3 s; parse fora da thread de UI.
- Comparação de duas árvores de 200 000 nós em menos de 1 s.

## 10. Critérios de aceite

- **CA-01** — Dado `{"n":"root","children":[{"n":"a","value":10},{"n":"b","value":5}]}`, então `root.bytes = 15`.
- **CA-02** — Dado um nó com `value: 100` e filhos que somam 80, então `bytes = 100`.
- **CA-03** — Dados dois irmãos com `n = "x"`, valores 3 e 4, então existe um único `x` com 7 bytes.
- **CA-04** — Dado um arquivo cuja raiz não tem `n`, então a abertura falha com "Arquivo não é uma análise de tamanho do Flutter".
- **CA-05** — Dado `old` com `a = 10` e `new` com `a = 12`, então `a` tem `delta = 2` e `status = grown`.
- **CA-06** — Dado `b` só em `old`, então `b` aparece no diff com `status = removed`, `newBytes = 0`.
- **CA-07** — Dado `c` só em `new`, então `status = added`, `oldBytes = 0`.
- **CA-08** — Dado `type: "apk"` na raiz, então `kind = apk`; sem `type`, `kind = desconhecido`.
- **CA-09** — Dado o filtro "Só mudanças", então nós `unchanged` sem descendentes alterados somem da árvore.
- **CA-10** — Dado um arquivo de 201 MiB, então ele é recusado sem ser lido por inteiro.
