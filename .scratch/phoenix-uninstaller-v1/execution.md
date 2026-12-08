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
| 01 | done | `299b119` | build, clippy, fmt, janela capturada |
| 02 | done | `6ff6104` | testes inventory + format, janela capturada |
| 03 | done | `e90e49c` | testes program_list, janela capturada |
| 04 | done | `42f22dd` | testes size_and_icon, janela capturada |
| 05 | done | `b0ebd9d` | testes uninstall + flow, fluxo na janela |
| 06 | done | `acaf540` | testes guard + leftovers + flow, revisão na janela |
| 07 | done | `d1c6af4` | testes removal + flow, fluxo completo na janela |

## Próximo passo

Nenhum: todos os tickets concluídos. Pendências manuais: aceitar o UAC no build release e o fim a fim no Windows Sandbox com instaladores MSI/NSIS/Inno reais.

## Decisões durante a execução

- Elevação em tempo de execução (relançamento `runas`) em vez de manifesto `requireAdministrator`, porque o GPUI já embute um manifesto. Debug roda sem elevação.
- `rustybuzz` removido dos overrides do perfil dev (não existe no grafo).
- O falso desinstalador de teste é um `[[bin]]` do core (`fake-uninstaller`), usado via `CARGO_BIN_EXE_*`.

## Revisão final (code-review desde base_sha)

Dois revisores independentes, somente leitura (Standards e Spec). Achados aceitos e corrigidos:

- **Spec/Standards P1:** `InstallLocation` compartilhado (ex.: `C:\Program Files`) virava evidência de atalhos e chaves de terceiros → a fotografia descarta pastas compartilhadas; pastas do desinstalador/ícone só contam como evidência quando pertencem ao programa (nome ou GUID); penalidade por nome agora considera todas as edições instaladas.
- **P1:** a revalidação liberava a pasta de um programa reinstalado → só entradas órfãs (desinstalador ausente) deixam de proteger a própria pasta; a remoção também confere o caminho real (pai resolvido) contra o guard.
- **P1:** acesso negado ao registro contava como chave ausente → `exists` só é falso para "não encontrado".
- **P1:** `..` não era resolvido → normalização lexical de `.`/`..`.
- **P1:** prefixos ambíguos sem aspas → só executa quando o maior prefixo `.exe` antes do primeiro switch existe e é o único existente.
- **P1:** pasta conhecida inexistente abortava o inventário → `KF_FLAG_DONT_VERIFY`.
- **P1:** `InstallLocation` que é junction era medido pelo destino → não é medido.
- **P2:** `WindowsInstaller=1` com GUID passa a desinstalar sempre via `msiexec /X`.
- **P2:** backups no mesmo segundo podiam colidir → pasta única com sufixo.
- **P2:** junction removida aparecia como "na Lixeira" → resultado próprio "Link removido; o destino foi preservado".
- **P2:** faixa "1–10 GB" passou a incluir 10 GB.
- **Standards:** imports no topo dos módulos (sem `use` dentro de funções nem caminhos qualificados em assinaturas), `match` exaustivo sem `_`/`other` sobre enums do projeto, "Remover 1 item"/"Remover N itens", falha ao pedir elevação mostra diálogo em pt-BR, abertura de chave por visão centralizada.

Achados mantidos de propósito:
- `other => panic!` em testes: asserção de tela inesperada, não lógica de produção.
- Junctions são removidas como link (não vão para a Lixeira), conforme a decisão "reparse points removidos como link"; o relatório agora diz isso.

### Segunda rodada (revisão das correções)

Aceitos e corrigidos:
- Comando sem aspas ambíguo virava "Desinstalador não encontrado" (falso órfão) → variante própria `Ambiguous`, nunca executada, resultado "Falhou"; a regra considera todos os prefixos `.exe` e um token iniciado por `-`/`/` só é switch se não tiver `\`.
- Programas instalados por junction perdiam a proteção → o guard protege a pasta (mesmo sendo link) e o destino resolvido.
- Entrada de desinstalação de programa reinstalado podia ser apagada → o guard protege as entradas dos programas que continuam instalados.
- Órfão MSI (produto desconhecido para o Windows Installer, código 1605) continuava protegido → órfão = executável ausente ou `MsiQueryProductState` desconhecido.
- `InstallLocation` dentro da pasta do Windows era aceito como evidência → tratado como pasta compartilhada.
- Atalhos para pastas do desinstalador/ícone eram evidência (fora do que a spec pede) → só a pasta de instalação qualifica um atalho.
- Tipos qualificados restantes nos testes → imports no topo.

Rejeitados com justificativa:
- Junction ancestral das raízes conhecidas: pastas conhecidas podem ser redirecionadas legitimamente (AppData/Documentos movidos); a regra da spec é não descer em junctions durante a varredura, o que se mantém.
- Reconhecer `msiexec` sem aspas em caminho com espaços: o `msiexec` só existe em System32, cujo caminho não tem espaços.
- Enviar junctions à Lixeira: a decisão da spec é "reparse points removidos como link"; o relatório diz que o destino foi preservado.

### Terceira rodada

Aceitos e corrigidos:
- Detecção de opções: palavra iniciada por `/` seguida de letra/dígito é sempre opção (nenhum segmento de caminho começa com `/`, então `/LOG=C:\x\report.exe` é argumento); iniciada por `-` só é opção se nomear algo e não tiver `\` (um `-` isolado ou `-Suite\uninstall.exe` fazem parte do caminho).
- Entrada reinstalada nas duas visões: o guard compara entradas de desinstalação pelo nome entre as raízes, já que o inventário lista o programa uma vez.
- Cópia do comando só nos ramos que a usam.

Rejeitados com justificativa:
- Junction intermediária no `InstallLocation` ao medir tamanho: a medição soma os arquivos do próprio programa; a regra de não seguir junctions vale para descer em pastas durante a varredura e para a pasta final.
- Vigiar processos de subpastas do Windows: vigiar `System32` faria a espera nunca terminar; o Job Object continua acompanhando o desinstalador e seus filhos.
- `msiexec` sem aspas em caminho com espaços e envio de links à Lixeira: mesmos motivos da segunda rodada.

### Quarta rodada

Aceitos e corrigidos:
- Palavras com `-` (ex.: pasta "-Beta Suite") deixam de encerrar o caminho: só palavras com `/` são opções; um `-opção` terminado em `.exe` torna o comando ambíguo (recusa conservadora).
- Entrada homônima entre raízes só é protegida quando chave e `DisplayName` coincidem com um programa instalado, para não esconder o órfão de outro programa.

### Quinta rodada

- Comparação de nomes do guard alinhada à do inventário (minúsculas Unicode). Depois disso, nenhum achado novo além dos já rejeitados.

## Validação integrada final

- `cargo test --workspace`: core 87 testes (guard 12, inventory 17, leftovers 15, removal 12, size_and_icon 5, uninstall 8 + fixtures), app 30 (flow 15, format 3, program_list 12) — todos verdes.
- `cargo clippy --workspace --all-targets` sem avisos; `cargo fmt --all --check` limpo.
- `cargo build --release -p phoenix-app` (thin LTO) conclui; build release completo do zero levou 1m53s, incrementais ~30–45 s.
- Janela debug: lista real (104 programas, mesma contagem de uma consulta PowerShell), ordenação por Nome; fluxo completo com demos em HKCU verificado antes das rodadas de revisão.
- A chave `HKCU\Software\PhoenixUninstallerTests` não sobra após os testes.

## Commits

`4f97c4d` tickets · `299b119` 01 · `6ff6104` 02 · `e90e49c` 03 · `42f22dd` 04 · `b0ebd9d` 05 · `acaf540` 06 · `d1c6af4` 07 · `780e49f` revisão 1 · `b0d6ef0` revisão 2 · `0f86f92` revisão 3 · `76f836a` revisão 4 · (este) revisão 5 e encerramento.
