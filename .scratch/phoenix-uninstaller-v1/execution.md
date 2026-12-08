# Execução: Phoenix Uninstaller v1

- **Fonte:** `spec.md`
- **Branch:** `main`
- **base_sha:** `578e1c03951bb4066eb49abf3eba379d5aa660ea`
- **Alterações preexistentes:** nenhuma (árvore limpa na base).
- **Costuras de teste confirmadas:** (1) API pública do core com Ambiente configurável; (2) modelo de estado da UI puro.
- **Ambiente de build:** CMake do VS 2026 (`Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin`) precisa estar no PATH.

## Grafo

01 → 02 → 03 → {04, 05}; 05 → 06 → 07

## Status

| Ticket | Status | Commit | Evidência |
|---|---|---|---|
| 01 | implemented | (ver commit) | build, clippy, fmt, janela capturada |
| 02 | implemented | (ver commit) | testes inventory + format, janela capturada |
| 03 | implemented | (ver commit) | testes program_list, janela capturada |
| 04 | implemented | (ver commit) | testes size_and_icon, janela capturada |
| 05 | implemented | (ver commit) | testes uninstall + flow, fluxo na janela |
| 06 | implemented | (ver commit) | testes guard + leftovers + flow, revisão na janela |
| 07 | implemented | (ver commit) | testes removal + flow, fluxo completo na janela |

## Próximo passo

Validação integrada e revisão final (code-review desde base_sha).

## Decisões durante a execução

- Elevação em tempo de execução (relançamento `runas`) em vez de manifesto `requireAdministrator`, porque o GPUI já embute um manifesto. Debug roda sem elevação.
- `rustybuzz` removido dos overrides do perfil dev (não existe no grafo).
- O falso desinstalador de teste é um `[[bin]]` do core (`fake-uninstaller`), usado via `CARGO_BIN_EXE_*`.
