<p align="center">
  <img src="apps/flask/assets/app-icon.png" alt="Ícone do Flask" width="128" height="128">
</p>

<h1 align="center">FLASK</h1>

<!-- GitHub strips color from HTML, so the colored initials use math rendering. -->
<div align="center">

${\color{#F7B83D}\textbf{F}}\text{lutter}\ {\color{#F7B83D}\textbf{L}}\text{og}\ {\color{#F7B83D}\textbf{A}}\text{nalyzer}\ \And\ {\color{#F7B83D}\textbf{S}}\text{ystem}\ {\color{#F7B83D}\textbf{K}}\text{it}$

</div>

<p align="center">
  <a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/danillo-ao/flask?label=vers%C3%A3o&color=f5a524" alt="Versão"></a>
  <a href="../../releases/latest"><img src="https://img.shields.io/github/release-date/danillo-ao/flask?label=lan%C3%A7ada&color=6b7280" alt="Data da release"></a>
  <a href="../../releases"><img src="https://img.shields.io/github/downloads/danillo-ao/flask/total?label=downloads&color=3b82f6" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/macOS-Apple%20Silicon-000000?logo=apple" alt="macOS Apple Silicon">
  <img src="https://img.shields.io/badge/VS%20Code-1.90%2B-007ACC?logo=visualstudiocode&logoColor=white" alt="VS Code 1.90+">
  <img src="https://img.shields.io/badge/Flutter-debug%20%7C%20profile-02569B?logo=flutter" alt="Flutter debug ou profile">
</p>

**Flask** é um debugger desktop para apps Flutter, inicialmente para **macOS**. Ele se conecta em tempo real ao **VS Code** e inspeciona o processo do app que está rodando (console, network, CPU, memória, performance, widgets e acessibilidade) **sem exigir nenhuma alteração no código do app**. Fica aberto numa segunda tela e acompanha sozinho cada sessão que você inicia no editor.

![Debug console do Flask com um app Flutter conectado](docs/screenshots/console.png)

## Download

Baixe a versão mais recente na [página de Releases](../../releases/latest).

| Arquivo | O que é | Versão mais recente |
| --- | --- | --- |
| `Flask-<versão>.dmg` | O app Flask para macOS 12 ou mais novo, em Apple Silicon | [Flask-0.1.4.dmg](../../releases/download/v0.1.4/Flask-0.1.4.dmg) |
| `flask-bridge-<versão>.vsix` | A extensão **Flask Bridge** para VS Code 1.90 ou mais novo | [flask-bridge-0.1.1.vsix](../../releases/download/v0.1.2/flask-bridge-0.1.1.vsix) |

Você precisa dos dois. O `.vsix` só vem anexado nas releases em que a extensão mudou: se a release mais recente não tiver o arquivo, use o da release anterior que tiver.

1. Abra o `.dmg` e arraste o **Flask** para **Aplicações**.
2. Instale a extensão no VS Code:

   ```bash
   code --install-extension flask-bridge-<versão>.vsix
   ```

   Ou, no VS Code: **Extensions → … → Install from VSIX…**

3. Se o macOS disser que o Flask não pode ser aberto porque o desenvolvedor não foi verificado (release sem assinatura), abra **Ajustes do Sistema → Privacidade e Segurança** e clique em **Abrir mesmo assim**.

O app inspecionado também precisa da extensão oficial **Dart** (Dart-Code) no VS Code, a mesma que você já usa para rodar apps Flutter.

## Como funciona

```mermaid
flowchart LR
    subgraph IDE[VS Code]
        DC[Extensão Dart/Flutter]
        EXT[Extensão Flask Bridge]
    end
    DA[Debug adapter Dart / flutter run]
    APP[App Flutter<br/>debug ou profile]
    FLASK[Flask.app<br/>macOS]

    DC -- DAP --> DA
    DA -- inicia e anexa --> APP
    EXT -. observa mensagens DAP .-> DC
    EXT -- WebSocket JSON-RPC<br/>127.0.0.1 + token --> FLASK
    FLASK -- Dart VM Service<br/>via DDS --> APP
```

1. O desenvolvedor roda o app pelo VS Code como sempre (F5).
2. A extensão **Flask Bridge** observa a sessão de debug e captura a URI do **Dart VM Service** que o debug adapter publica.
3. A extensão envia essa URI ao Flask por um canal local autenticado.
4. O Flask se conecta ao VM Service (o mesmo protocolo que o DevTools usa) e passa a coletar dados do processo.

O app não importa nenhum pacote do Flask, não é recompilado e não sabe que o Flask existe. O vínculo é com o **processo em execução**.

## Primeiros passos

1. Abra o Flask. Com a extensão ativa, a barra de status mostra **VS Code conectado**.
2. Abra a pasta do projeto Flutter no VS Code. O projeto aparece no Flask em **Projetos no VS Code**.
3. Rode o app em debug ou profile pelo VS Code (F5), ou clique em **Executar em debug** no Flask, que pede ao VS Code para iniciar.
4. A sessão aparece em **Apps**, na barra lateral, com dispositivo, versões do Dart e do Flutter e os isolates. A partir daí todas as abas mostram dados desse app.

Com mais de uma sessão aberta, você escolhe qual delas as abas mostram. Quando a sessão termina no VS Code, ela fica marcada como **Encerrada** no Flask até você removê-la.

## Funcionalidades

### Debug console

- Recebe `print`, `stdout`, `stderr`, `dart:developer` `log()` e erros do Flutter, com o horário de cada entrada.
- Filtra por nível (Fine, Config, Info, Warning, Severe), por origem e por texto, com a contagem de cada nível.
- Lista os loggers com a contagem de cada um e agrupa as entradas por logger.
- Expande objetos estruturados enviados no `log()` e avalia expressões Dart no app.
- Exporta o que está visível para `.log` ou JSONL, ou grava tudo em disco enquanto a sessão durar.

### Requisições

- Mostra o tráfego HTTP feito por `dart:io`: método, URL, status, tipo, tamanho, tempo e horário.
- Filtra por método, por faixa de status, só erros, só lentas (mais de 1 s) e por URL, com o resumo de tempo e bytes transferidos.
- Abre cabeçalhos e corpos de cada requisição, com as credenciais mascaradas.
- Exporta a sessão como HAR e copia uma requisição como cURL.

![Aba Requisições com o tráfego HTTP do app](docs/screenshots/network.png)

### Memória

- Gráfico ao vivo de heap, capacidade, memória externa e RSS, com as coletas de GC marcadas. Passe o mouse ou clique para inspecionar um ponto.
- Força um GC quando você pede.
- Captura perfis de alocação por classe, compara dois perfis e mostra o caminho de retenção de uma instância de amostra (quem segura aquela classe viva).

![Aba Memória com o gráfico de heap e RSS](docs/screenshots/memory.png)

### Performance

- FPS médio, frames com jank e tempo médio de build e raster, com o p90.
- Gráfico de tempo por frame contra o orçamento do display (16,7 ms a 60 Hz). Clique num frame para ver os detalhes.
- Ranking dos frames mais lentos.
- Rastreamento aprimorado (builds, layouts, paints), contagem de rebuilds por widget e exportação da timeline.

![Aba Performance com frames acima do orçamento](docs/screenshots/performance.png)

### Flutter Inspector

- Árvore de widgets com busca por tipo, só com os widgets do seu código ou com todos.
- **Selecionar widget no app**: clique na tela do app e o widget é selecionado na árvore.
- Prévia do widget sob demanda, layout, propriedades e o local de criação, com **Abrir no VS Code** na linha exata.
- Atalhos para expandir tudo, mostrar bordas (debug paint) e contar rebuilds.

![Flutter Inspector com um widget selecionado e a prévia](docs/screenshots/inspector.png)

### Acessibilidade

- Lê a árvore de semântica do app e aponta os problemas, como nós interativos sem rótulo.
- Mostra a árvore completa com ações, flags e tamanho de cada nó.
- A semântica só fica ligada enquanto você analisa, porque ela deixa cada frame um pouco mais caro.

![Auditoria de acessibilidade com nós sem rótulo](docs/screenshots/accessibility.png)

### Outras ferramentas

| Aba | O que faz |
| --- | --- |
| CPU | Grava um intervalo e mostra onde o tempo foi gasto, com três taxas de amostragem |
| Call Stack | Quando o VS Code pausa o app num breakpoint ou exceção, mostra o stack completo, inclusive a cadeia `await`, e as variáveis de cada frame |
| App Size | Abre o JSON gerado por `flutter build <alvo> --analyze-size`, navega nele e compara duas versões |
| Deep Links | Valida a configuração de Android App Links e iOS Universal Links do projeto, sem consultar o domínio |
| VS Code Bridge | Mostra a saúde de cada janela vinculada (último sinal, latência, versão da extensão) e as sessões recentes |
| Sobre | Versão do Flask e atualizações |

## Atualizações

O Flask consulta a release mais recente deste repositório ao abrir. Na aba **Sobre**, **Buscar atualizações** baixa o `.dmg` novo, confere o SHA-256 publicado pelo GitHub (e o Team ID, quando o app é assinado), troca o app no lugar e pede para reiniciar.

A atualização não funciona com o Flask aberto direto do `.dmg` ou instalado numa pasta sem permissão de escrita. A aba Sobre diz o motivo. A extensão do VS Code continua sendo atualizada à parte, pelo `.vsix` da release.

## Princípios

| Princípio | Significado |
|---|---|
| Zero instrumentação | Nada é adicionado ao código ou às dependências do app inspecionado. |
| Observador não intrusivo | O Flask nunca pausa, retoma, faz step nem gerencia breakpoints. O controle de execução é do VS Code. |
| Tempo real | Sessões aparecem e somem no Flask conforme são iniciadas e encerradas no VS Code. |
| Local | Nenhum dado do app sai da máquina. Não há telemetria nem servidor remoto. A única chamada externa é a busca de atualizações no GitHub. |
| Spec antes de código | Todo comportamento nasce de uma spec aprovada. Specs são imutáveis. |

## Limitações conhecidas

- Funciona apenas com apps em modo **debug** ou **profile**. Em release não existe VM Service.
- O inspetor de network enxerga tráfego feito por `dart:io` (`HttpClient`, `package:http` com `IOClient`, `dio` com adapter padrão). Clientes nativos (`cupertino_http`, `cronet_http`) e Flutter Web não são capturados.
- A sessão precisa ser iniciada pelo VS Code com a extensão Dart oficial (Dart-Code).
- Só macOS em Apple Silicon por enquanto.

## Desenvolvimento

O app é escrito em Rust (`egui`) e a extensão em TypeScript. Você precisa do Rust estável, do Node com `pnpm` e, para a conferência manual, do SDK do Flutter.

```bash
make setup
```

| Comando | O que faz |
| --- | --- |
| `make run` | Roda o Flask a partir do código |
| `make install-ext` | Empacota a extensão e instala a build local no VS Code |
| `make test` | Testes do app (unitários e de integração) e da extensão |
| `make check` | `clippy` e testes |
| `make dmg` | Gera `apps/flask/target/dist/Flask-<versão>.dmg` (assina se `FLASK_SIGN_IDENTITY` estiver definido) |
| `make release` | Gera o `.dmg` (e o `.vsix`, se a extensão mudou), cria a tag `v<versão>` e publica a release com o `gh` |

`make help` lista todos os comandos.

## Documentação

| Documento | Conteúdo |
|---|---|
| [docs/product/vision.md](docs/product/vision.md) | Problema, público, escopo do MVP e roadmap |
| [docs/architecture/overview.md](docs/architecture/overview.md) | Visão de sistema, componentes e fluxos |
| [docs/architecture/clean-architecture.md](docs/architecture/clean-architecture.md) | Camadas, regra de dependência e estrutura de pastas |
| [docs/domain/bounded-contexts.md](docs/domain/bounded-contexts.md) | Bounded contexts e mapa de contextos |
| [docs/domain/ubiquitous-language.md](docs/domain/ubiquitous-language.md) | Glossário da linguagem ubíqua |
| [docs/process/spec-driven-development.md](docs/process/spec-driven-development.md) | Processo de specs e regra de imutabilidade |
| [docs/process/conventions.md](docs/process/conventions.md) | Convenções de código, testes, commits e branches |
| [docs/adr/](docs/adr/README.md) | Registro de decisões de arquitetura |
| [specs/](specs/README.md) | Índice e status das specs |

## Estrutura do repositório

```
flask/
├── apps/flask/                      # app desktop em Rust (macOS), empacotado em .dmg
├── extensions/vscode-flask-bridge/  # extensão do VS Code (TypeScript)
├── specs/                           # specs (fonte da verdade do comportamento)
├── docs/                            # produto, arquitetura, domínio, processo, ADRs e prints
└── scripts/                         # release
```

## Contribuindo

Leia [docs/process/spec-driven-development.md](docs/process/spec-driven-development.md) antes de abrir qualquer PR. Nenhuma mudança de comportamento entra sem uma spec aprovada.
