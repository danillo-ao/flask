# ADR-0005 — Distribuição fora da Mac App Store, sem App Sandbox

| Campo | Valor |
|---|---|
| Status | Proposta |
| Data | 2026-12-18 |
| Substitui | — |

## Contexto

Com App Sandbox ligado, o diretório `~/Library/Application Support` do Flask é redirecionado para `~/Library/Containers/<bundle-id>/Data/...`. A extensão do VS Code teria que conhecer esse caminho interno, e o sandbox também restringe abrir conexões arbitrárias. Apps da Mac App Store são obrigados a usar App Sandbox.

## Decisão

- O Flask é distribuído **fora da Mac App Store**, como `.dmg` assinado com **Developer ID** e **notarizado** pela Apple.
- O entitlement `com.apple.security.app-sandbox` fica **desligado**. Hardened Runtime fica **ligado**.
- Os entitlements de debug do Flutter (`com.apple.security.cs.allow-jit` etc.) seguem o padrão do template Flutter para release.

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Mac App Store com sandbox | Quebra o arquivo de descoberta e adiciona revisão da Apple a cada versão |
| Sandbox + App Group compartilhado | App Groups não são acessíveis a uma extensão do VS Code |

## Consequências

- Gatekeeper aceita o app normalmente por causa da notarização.
- Atualizações automáticas precisam de mecanismo próprio (ex.: Sparkle), a ser decidido em ADR futura.
- O Flask roda com as permissões do usuário; a disciplina de segurança do [overview](../architecture/overview.md#fronteiras-de-confiança) é obrigatória.
