# SPEC-0041 — Aba Configurações

| Campo | Valor |
|---|---|
| Status | Implementada |
| Contexto | Settings |
| Criada em | 2026-12-28 |
| Depende de | SPEC-0034, SPEC-0035, SPEC-0039 |
| Altera | SPEC-0035 (seções 3, 5, 6, 8 e CA-05, CA-07, CA-08), SPEC-0039 (seção 8, ponto da aba Sobre) |
| Substitui | — |

> Imutável depois do merge na `main`. Apenas a linha **Status** pode mudar. Para mudar comportamento, crie uma spec nova. Veja [o processo](../docs/process/spec-driven-development.md).

## 1. Contexto e problema

O Flask não tem um lugar para o usuário decidir como o próprio app se comporta. Dois casos mostram a falta:

- Pela [SPEC-0035](SPEC-0035-about-and-self-update.md), o Flask busca, baixa e instala uma versão nova a cada abertura. Desligar a busca ficou fora de escopo, e quem quer escolher a hora de atualizar, ou evitar o acesso à rede ao abrir, não tem como.
- A posição dos detalhes da requisição ([SPEC-0034](SPEC-0034-network-detail-placement.md)) e o modo do menu lateral ([SPEC-0039](SPEC-0039-collapsible-sidebar.md)) já são gravados em `preferences.json`, mas cada um só pode ser mudado na própria tela. O controle da posição nem aparece sem uma requisição selecionada.

A SPEC-0034 deixou "uma tela geral de configurações do Flask" fora de escopo. Esta spec a cria e altera a SPEC-0035 para que a atualização siga a escolha do usuário.

## 2. Objetivo

Uma aba "Configurações" reúne as escolhas que valem para o Flask inteiro, com ou sem app conectado. Nela o usuário decide se as atualizações são instaladas sozinhas, só avisadas ou buscadas apenas quando ele pedir, e escolhe o modo do menu lateral e a posição dos detalhes da requisição. Cada mudança vale na hora, sem botão de salvar, e continua valendo nas próximas aberturas. Quem nunca abrir a aba não percebe diferença nenhuma.

## 3. Fora de escopo

- Tema claro, idioma, tamanho de fonte e atalhos de teclado.
- Limites e intervalos das ferramentas: tamanho do buffer do console, limite de requisição lenta, intervalos de coleta.
- Gravar filtros, agrupamentos e tamanhos de painéis.
- Escolher a aba em que o Flask abre.
- Buscar atualizações periodicamente com o Flask aberto, pular uma versão específica e canais de pré-release.
- Cancelar uma busca ou instalação em andamento.
- Configurações por projeto ou por app, exportar, importar e "restaurar padrões".
- Configurar a extensão do VS Code.

## 4. Termos novos

| Termo | Nome no código | Definição |
|---|---|---|
| Configuração | `Setting` | Escolha do usuário sobre o comportamento do próprio Flask, gravada em `preferences.json`. Não confundir com `Preference`, que é do app inspecionado. |
| Política de atualização | `UpdatePolicy` | O que o Flask faz sozinho com versões novas: instala (`Automatic`), só avisa (`Notify`) ou nem busca (`Manual`). |

## 5. Modelo de domínio

**Settings** não tem agregado nem estado próprio. Cada configuração pertence ao contexto que a usa, e a aba a lê e a altera pelo `public.rs` dele:

| Configuração | Dono | Valores | Padrão |
|---|---|---|---|
| `UpdatePolicy` | Update | `Automatic`, `Notify`, `Manual` | `Automatic` |
| `SidebarMode` | Session | `Expanded`, `Collapsed` | `Expanded` |
| `DetailPlacement` | Network | `Bottom`, `Right` | `Bottom` |

Invariante: existe um só valor vigente por configuração. Mudar pela aba ou pelo controle da própria tela tem o mesmo efeito, e os dois lugares mostram sempre o mesmo valor.

**`Update`** (SPEC-0035) passa a receber a política e ganha um estado:

| Estado | Significado |
|---|---|
| `Available { release }` | A release publicada é mais nova e espera o usuário mandar instalar. |

Invariantes, além das da SPEC-0035 que continuam valendo:

- Ao encontrar uma versão mais nova, vale a política **daquele momento**: `Automatic` vai para `Installing`; `Notify` e `Manual` vão para `Available`.
- De `Available` só se sai para `Installing`, por pedido do usuário. Uma busca pedida em `Available` não faz nada.
- Mudar a política não inicia, não cancela e não desfaz nada: não dispara busca, não interrompe `Checking` nem `Installing`, e não instala sozinha a versão que está em `Available`.
- As verificações de SHA-256 e assinatura são as mesmas em todas as políticas.

Nenhum evento de domínio.

## 6. Casos de uso

| Caso de uso | Gatilho | Efeito |
|---|---|---|
| Mudar uma configuração | Usuário escolhe outra opção na aba | O valor novo passa a valer na hora e é gravado |
| Abrir o Flask | Inicialização | Lê a política gravada **antes** de decidir se busca |
| Buscar ao abrir (altera a SPEC-0035) | Abertura do Flask, se não `Unavailable` | `Automatic` e `Notify`: busca uma vez. `Manual`: não busca, e o estado fica em `Idle` |
| Buscar atualizações (altera a SPEC-0035) | Botão "Buscar atualizações" | Busca em qualquer política. Com versão mais nova: `Automatic` instala; `Notify` e `Manual` vão para `Available` |
| Instalar a versão disponível | Botão "Instalar X.Y.Z" na aba Sobre | Instala a release guardada em `Available`, sem nova consulta ao GitHub. Termina em `ReadyToRestart` ou `Failed` |

## 7. Contratos externos

Só o sistema de arquivos local, no `preferences.json` da SPEC-0034 (`~/Library/Application Support/Flask/`):

- Campo novo: `{"update": {"policy": "automatic" | "notify" | "manual"}}`.
- `sidebar.mode` e `network.detail_placement` continuam como estão.
- Arquivo ausente, ilegível, com JSON inválido ou com valor desconhecido vale `"automatic"`.
- A gravação segue a SPEC-0034: arquivo temporário e renomeação, com os outros campos preservados.
- Nenhum dado do app inspecionado entra no arquivo.

Em `Manual`, o Flask não faz nenhuma requisição ao GitHub enquanto o usuário não clica em "Buscar atualizações".

## 8. Interface

**Navegação.** Novo destino "Configurações", com o ícone `settings-01` do Hugeicons ([ADR-0008](../docs/adr/0008-icones-hugeicons.md)), no último grupo, logo acima de "Sobre". Altera a SPEC-0035, em que "Sobre" ficava sozinho no grupo.

**Tela.** Segue o sistema "Bancada" ([ADR-0012](../docs/adr/0012-sistema-visual-bancada.md)), na mesma coluna centralizada da aba Sobre. O artefato de referência ([ADR-0010](../docs/adr/0010-artefato-de-referencia-do-front-end.md)) não tem esta tela, e a divergência fica registrada no PR que a implementar. Os textos:

| Seção | Configuração | Opções |
|---|---|---|
| Atualizações | "Quando houver uma versão nova" | "Instalar automaticamente": "Busca ao abrir, baixa e instala. Você só reinicia." |
| | | "Só avisar": "Busca ao abrir e espera você mandar instalar." |
| | | "Não buscar": "Só busca quando você clicar em Buscar atualizações, na aba Sobre." |
| Interface | "Menu lateral" | "Expandido", "Recolhido" |
| Interface | "Detalhes da requisição" | "Embaixo da tabela", "À direita da tabela" |

- As opções de cada configuração são exclusivas e a vigente aparece marcada, não só pela cor. Todas entram na ordem de Tab, são acionadas por Enter ou Espaço e têm nome e estado para leitor de tela.
- Mudar "Menu lateral" anima o menu como o botão da SPEC-0039.
- **Atualização indisponível** (`Unavailable`): a escolha continua habilitada e gravável, com a linha "Atualização indisponível: <motivo>." abaixo dela.
- **Falha ao gravar:** abaixo da configuração mudada aparece "Não foi possível salvar: <motivo>. A escolha vale até o Flask fechar.". A mensagem some quando uma gravação dessa configuração dá certo.
- Não há estado vazio nem de carregamento: a tela sempre tem todos os valores.

**Aba Sobre.** A tabela de estados da SPEC-0035 ganha uma linha:

| Estado | Linha de estado | Botão |
|---|---|---|
| `Available` | "Versão X.Y.Z disponível." | "Instalar X.Y.Z" (ação principal) |

**Ponto âmbar em "Sobre".** Aparece também em `Available`. A dica com o menu recolhido (SPEC-0039) é "Sobre, versão nova disponível" em `Available` e continua "Sobre, versão nova instalada" em `ReadyToRestart`.

## 9. Requisitos não funcionais

- Uma mudança aparece na interface no quadro seguinte ao clique.
- Falha ao gravar nunca impede a mudança de valer na execução atual.
- As configurações são lidas uma vez, na abertura, sem atrasá-la.

## 10. Critérios de aceite

- **CA-01** — Dado nenhum `preferences.json`, ou um com JSON inválido ou `"policy": "weekly"`, quando o Flask abre, então a política é `Automatic`; dado `"notify"` ou `"manual"`, então é `Notify` ou `Manual`.
- **CA-02** — Dada a política `Automatic` e uma release mais nova, quando o Flask abre, então ele busca uma vez, o `Installer` recebe a release e o estado termina em `ReadyToRestart`.
- **CA-03** — Dada a política `Notify` e uma release 0.2.0 mais nova, quando o Flask abre, então ele busca uma vez, o estado é `Available` com a versão 0.2.0 e o `Installer` não é chamado.
- **CA-04** — Dada a política `Manual`, quando o Flask abre, então o `ReleaseFeed` não é chamado e o estado é `Idle`; quando o usuário clica "Buscar atualizações" e há uma release mais nova, então o estado é `Available` e o `Installer` não é chamado.
- **CA-05** — Dado `Available`, quando o usuário clica "Instalar X.Y.Z", então o `Installer` recebe a mesma release encontrada, o `ReleaseFeed` não é chamado de novo e o estado termina em `ReadyToRestart`, ou em `Failed` se a instalação falha.
- **CA-06** — Dado `Available`, quando uma busca é pedida ou a política muda para `Automatic`, então nem o `ReleaseFeed` nem o `Installer` são chamados e o estado não muda.
- **CA-07** — Dada uma busca em andamento iniciada em `Automatic`, quando a política muda para `Notify` antes da resposta e a release é mais nova, então o estado é `Available` e o `Installer` não é chamado.
- **CA-08** — Dado `preferences.json` com `sidebar.mode`, `network.detail_placement` e um campo desconhecido, quando a política muda para `Notify`, então `update.policy` é `"notify"` e os outros campos continuam iguais.
- **CA-09** — Dada uma falha ao gravar, quando uma configuração muda, então o valor novo vale na execução atual e a aba mostra "Não foi possível salvar: <motivo>. A escolha vale até o Flask fechar."; quando a gravação seguinte dessa configuração dá certo, então a mensagem some.
- **CA-10** — Dado o menu `Expanded`, quando o usuário escolhe "Recolhido" na aba, então o modo é `Collapsed` e é gravado; quando ele expande pelo botão do menu, então a aba mostra "Expandido".
- **CA-11** — Dada a posição `Bottom`, quando o usuário escolhe "À direita da tabela" na aba, então a posição é `Right` e é gravada; quando ele escolhe "Detalhes embaixo" na tela de Requisições, então a aba mostra "Embaixo da tabela".
- **CA-12** — Dado `Available` com a versão 0.2.0, então a linha de estado da aba Sobre é "Versão 0.2.0 disponível.", o botão é "Instalar 0.2.0" e a dica do item recolhido é "Sobre, versão nova disponível"; em `ReadyToRestart`, a dica é "Sobre, versão nova instalada".
- **CA-13** — Dada a navegação, então "Configurações" é o penúltimo destino, no mesmo grupo de "Sobre", e a aba abre sem nenhuma sessão.
