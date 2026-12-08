# 01: Workspace, build e janela elevada

**Fonte:** `../spec.md` — histórias 73, 74 (estrutura), 76–79; decisões "Estrutura e stack".

**O que entregar:** workspace com core e app, toolchain fixado, perfis de build equilibrados e um binário `phoenix-uninstaller` que pede UAC e abre uma janela escura com destaque verde e barra de título própria.

**Bloqueado por:** Nenhum.

**Status:** implemented

## Critérios de aceite
- [x] Toolchain fixado em 1.100.1 MSVC; lockfile versionado; `gpui-kit` fixado.
- [x] Perfil release: opt-level 3, thin LTO, codegen-units 16, sem debug, strip; overrides dev para os pacotes de UI.
- [x] Elevação obrigatória em release e subsistema `windows` no binário (ver desvio abaixo).
- [x] A janela abre com tema escuro, destaque verde e barra de título própria.

## Evidências de implementação

- `cargo build -p phoenix-app`, `cargo clippy --workspace`, `cargo fmt --all --check`: sem avisos.
- Janela debug aberta e capturada: tema escuro, título verde, botões de janela próprios.

### Desvios da spec
- **Manifesto:** o `gpui-pre` já embute um manifesto `asInvoker` (feature padrão `windows-manifest`); um segundo manifesto quebra o link (`CVT1100: recurso duplicado MANIFEST`). A elevação passou a ser pedida em tempo de execução: o binário release se relança com o verbo `runas` quando não está elevado e encerra se o usuário recusar o UAC. Builds debug rodam como o usuário atual para permitir `cargo run` em terminal comum.
- **Perfil dev:** `rustybuzz` saiu da lista de overrides porque não existe no grafo do `gpui-kit` 0.13 (Cargo avisava que o spec não correspondia a nenhum pacote).
