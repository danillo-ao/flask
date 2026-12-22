# ADR-0013 — Atualização automática pelas releases do GitHub

| Campo | Valor |
|---|---|
| Status | Proposta |
| Data | 2026-12-22 |
| Substitui | — |
| Complementa | [ADR-0005](0005-distribuicao-sem-app-sandbox.md), [ADR-0007](0007-flask-app-em-rust.md) |

## Contexto

O [ADR-0005](0005-distribuicao-sem-app-sandbox.md) deixou a atualização automática "a ser decidida em ADR futura", e o [ADR-0007](0007-flask-app-em-rust.md) a manteve pendente. Hoje uma versão nova sai por `make release` (`scripts/release.sh`): a tag `v<versão>` e uma release no GitHub com o anexo `Flask-<versão>.dmg`, assinado e notarizado só quando `FLASK_SIGN_IDENTITY` e `FLASK_NOTARY_PROFILE` estão definidos.

O repositório `danillo-ao/flask` é privado. A API do GitHub não lista releases de repositório privado sem token, e um token embutido no app vazaria para quem o instalasse.

## Decisão

- **Fonte das versões:** a release mais recente do repositório `danillo-ao/flask`, que **passa a ser público**, lida em `GET https://api.github.com/repos/danillo-ao/flask/releases/latest`. Esse endpoint já ignora rascunhos e pré-releases. O `make release` continua como está.
- **Sem dependência nova.** O Flask usa ferramentas que o macOS já traz, chamadas por `tokio::process` (feature já habilitada) na camada `infrastructure`: `curl` para HTTPS, `shasum` para o SHA-256, `hdiutil` para montar o `.dmg`, `codesign` para ler a assinatura, `ditto` para copiar o bundle e `open` para reabrir.
- **Integridade:** o SHA-256 do `.dmg` baixado tem que bater com o campo `digest` que a API do GitHub devolve para o anexo. Se o Flask em execução é assinado com um Team ID, o bundle novo tem que passar em `codesign --verify --deep --strict` com o **mesmo** Team ID. Se o Flask em execução não é assinado (release sem `FLASK_SIGN_IDENTITY`), vale só o SHA-256.
- **Instalação no lugar:** o bundle novo é copiado para o mesmo diretório do bundle atual e trocado por renomeação, sem pedir senha de administrador. Se a troca falha no meio, o bundle atual volta ao lugar.
- **Reinício:** a nova instância só abre depois que o processo atual termina, para nunca existirem duas bridges ao mesmo tempo.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Sparkle | Framework Objective-C: exige embutir o `.framework` no bundle, uma ponte FFI num app `egui`, chaves EdDSA e um appcast hospedado à parte. Resolve o mesmo problema com bem mais peças |
| Crates `self_update` ou `reqwest` | Trazem uma pilha TLS e dezenas de dependências para fazer o que o `curl` do sistema já faz |
| Repositório público só com as releases | Mantém o código privado, mas exige um segundo repositório e mudar o `release.sh`. Descartado por decisão do mantenedor: o repositório principal fica público |
| Ler as releases pelo `gh` autenticado do usuário | Só funciona para quem tem o `gh` instalado e acesso ao repositório |
| Token do GitHub embutido no app | Vaza o token para qualquer pessoa com o `.dmg` |

## Consequências

- **Pré-requisito:** o repositório `danillo-ao/flask` precisa ser público antes de a funcionalidade ir para uma release. Com ele privado, toda busca falha com "GitHub respondeu 404".
- Um arquivo baixado pelo `curl` não recebe o atributo `com.apple.quarantine`, então o Gatekeeper não avalia o bundle novo. A verificação de SHA-256 e de Team ID do próprio Flask é a única barreira, e por isso é obrigatória.
- Enquanto as releases saírem sem assinatura, a garantia é só a do HTTPS do GitHub: quem publicar uma release no repositório controla o que os usuários instalam. Assinar com Developer ID fecha isso.
- A busca manda ao GitHub só o IP do usuário e o cabeçalho `User-Agent: Flask/<versão>`. Nenhum dado do app inspecionado sai da máquina.
- A API sem autenticação aceita 60 requisições por hora por IP. Uma busca ao abrir e as manuais ficam muito abaixo disso.
- O Flask instalado num diretório sem permissão de escrita do usuário, ou aberto direto do `.dmg` (App Translocation), não consegue se atualizar. A interface diz o motivo.
- A extensão do VS Code continua atualizada à parte, pelo `.vsix` da release.
