# ADR-0006 — Clean Architecture organizada por bounded context

| Campo | Valor |
|---|---|
| Status | Proposta |
| Data | 2026-12-18 |
| Substitui | — |

## Contexto

O Flask tem ferramentas quase independentes (console, network, CPU, memória, performance) que compartilham só o ciclo de vida da sessão. O protocolo do VM Service é de terceiros e muda entre versões do SDK; ele não pode vazar para as regras do produto.

## Decisão

- O código é dividido primeiro por **bounded context** (`contexts/<nome>/`) e, dentro de cada um, pelas camadas `domain`, `application`, `infrastructure`, `presentation`.
- A regra de dependência aponta para dentro. O domínio é Dart puro.
- Cada contexto expõe apenas `public.dart` (eventos publicados e read models). Contextos se comunicam por eventos num barramento em memória.
- Tipos do `package:vm_service` ficam em adaptadores de infraestrutura (anticorruption layer) de cada contexto.
- Detalhes em [docs/architecture/clean-architecture.md](../architecture/clean-architecture.md).

## Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Camadas globais (`lib/domain`, `lib/data`, `lib/ui`) | Junta contextos sem relação na mesma pasta e incentiva acoplamento entre eles |
| Um pacote Dart por contexto | Isolamento mais forte, mas custo de manutenção alto antes de existir código. Pode ser adotado depois com ADR nova |
| Usar os tipos do `vm_service` direto no domínio | Acopla regras de produto a um protocolo de terceiros |

## Consequências

- Uma funcionalidade nova fica quase toda dentro de um único diretório.
- Há tradução explícita entre tipos do VM Service e do domínio: mais código de mapeamento, em troca de domínio testável sem VM.
- As regras de importação precisam de verificação automática no CI; sem isso, a arquitetura se degrada.
