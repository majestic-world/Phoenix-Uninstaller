# 02: Inventário e lista de programas

**Fonte:** `../spec.md` — histórias 1–4, 7, 8, 10, 11, 12; decisões "Ambiente", "Inventário", "Comando de desinstalação".

**O que entregar:** ao abrir o app, a lista mostra os programas Win32 instalados (HKLM 64/32 e HKCU), sem ocultos nem duplicatas, com nome, tamanho estimado e data formatados em pt-BR ou "—".

**Bloqueado por:** 01.

**Status:** ready-for-agent

## Critérios de aceite
- [ ] Core lê as raízes Uninstall do Ambiente e devolve Programas instalados com id estável, nome, editor, versão, pasta, data, tamanho (origem), ícone, comando resolvido e chave.
- [ ] Regras de ocultação e remoção de duplicatas aplicadas.
- [ ] `InstallDate` com fallback para a última escrita da chave.
- [ ] Comando resolvido: aspas, sem aspas com espaços, MSI `/I`→`/X` via msiexec do System32, executável ausente.
- [ ] Lista virtualizada na janela com tamanho e data em pt-BR.
- [ ] Testes de integração do core contra `HKCU\Software\PhoenixUninstallerTests`.

## Evidências de implementação
