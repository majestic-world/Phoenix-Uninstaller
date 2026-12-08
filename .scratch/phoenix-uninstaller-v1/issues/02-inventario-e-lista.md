# 02: Inventário e lista de programas

**Fonte:** `../spec.md` — histórias 1–4, 7, 8, 10, 11, 12; decisões "Ambiente", "Inventário", "Comando de desinstalação".

**O que entregar:** ao abrir o app, a lista mostra os programas Win32 instalados (HKLM 64/32 e HKCU), sem ocultos nem duplicatas, com nome, tamanho estimado e data formatados em pt-BR ou "—".

**Bloqueado por:** 01.

**Status:** implemented

## Critérios de aceite
- [x] Core lê as raízes Uninstall do Ambiente e devolve Programas instalados com id estável, nome, editor, versão, pasta, data, tamanho (origem), ícone, comando resolvido e chave.
- [x] Regras de ocultação e remoção de duplicatas aplicadas.
- [x] `InstallDate` com fallback para a última escrita da chave.
- [x] Comando resolvido: aspas, sem aspas com espaços, MSI `/I`→`/X` via msiexec do System32, executável ausente.
- [x] Lista virtualizada na janela com tamanho e data em pt-BR.
- [x] Testes de integração do core contra `HKCU\Software\PhoenixUninstallerTests`.

## Evidências de implementação

- `cargo test -p phoenix-core --test inventory`: 9 testes passam (ocultos, duplicatas, detalhes, fallback de data, tamanho desconhecido, comando com aspas, sem aspas com executável plantado, MSI `/I`→`/X`, executável ausente).
- `cargo test -p phoenix-app --test format`: 3 testes passam (unidades binárias com vírgula, dd/mm/aaaa, "—").
- Janela debug capturada listando os programas reais com tamanho e data em pt-BR.
