# 04: Tamanho calculado e ícones

**Fonte:** `../spec.md` — histórias 5, 6, 9; decisão "Inventário" (tamanho e ícone).

**O que entregar:** a lista aparece na hora; tamanhos das pastas de instalação são calculados em segundo plano sem seguir reparse points e substituem o estimado; cada linha mostra o ícone do programa ou um genérico.

**Bloqueado por:** 03.

**Status:** implemented

## Critérios de aceite
- [x] Cálculo recursivo de tamanho ignora reparse points (teste com junction).
- [x] Atualização progressiva na UI sem travar.
- [x] Ícone de `DisplayIcon` → executável do desinstalador → genérico, com cache.

## Evidências de implementação

- `cargo test -p phoenix-core --test size_and_icon`: 4 testes passam (soma sem seguir junction, sem tamanho para pasta ausente ou compartilhada, ícone 32×32 com alfa do notepad, sem ícone para arquivo sem ícones).
- Janela debug: ícones reais em cada linha (genérico onde não há ícone legível) e tamanhos calculados substituindo os estimados (ex.: God of War Ragnarök 175,9 GB).
- Decisão: pasta de instalação igual a raiz de unidade, pasta conhecida ou ancestral de uma não tem tamanho calculado (entradas quebradas com `InstallLocation = C:\Program Files`).
