# 04: Tamanho calculado e ícones

**Fonte:** `../spec.md` — histórias 5, 6, 9; decisão "Inventário" (tamanho e ícone).

**O que entregar:** a lista aparece na hora; tamanhos das pastas de instalação são calculados em segundo plano sem seguir reparse points e substituem o estimado; cada linha mostra o ícone do programa ou um genérico.

**Bloqueado por:** 03.

**Status:** ready-for-agent

## Critérios de aceite
- [ ] Cálculo recursivo de tamanho ignora reparse points (teste com junction).
- [ ] Atualização progressiva na UI sem travar.
- [ ] Ícone de `DisplayIcon` → executável do desinstalador → genérico, com cache.

## Evidências de implementação
