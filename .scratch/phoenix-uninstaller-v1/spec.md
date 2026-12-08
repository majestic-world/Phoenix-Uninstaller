# Phoenix Uninstaller v1

Status: ready-for-agent

## Problem Statement

Quem usa Windows acumula programas e quer removê-los por completo: tanto o programa quanto o "lixo" que o desinstalador oficial deixa para trás (pastas, chaves de registro, atalhos). As ferramentas existentes resolvem isso de formas insatisfatórias para o usuário:

- O Bulk-Crap-Uninstaller (BCU) é completo e open source, mas tem etapas demais e torna a desinstalação demorada.
- O IObit Uninstaller é direto e tem o visual preferido, mas é proprietário.
- Remover "lixo" automaticamente é arriscado: um falso positivo pode apagar dados de outro programa ou do próprio Windows.

O usuário quer um desinstalador direto, com visual no estilo IObit, que use o desinstalador oficial de cada programa, liste os restos sem apagar nada sozinho e só remova o que ele próprio selecionou.

## Solution

O Phoenix Uninstaller é um app desktop para Windows 10/11 x64, escrito em Rust com GPUI (via GPUI Kit), com tema escuro e destaque verde, e textos em pt-BR.

1. Ao abrir, mostra todos os programas Win32 instalados (o mesmo conjunto de "Programas e Recursos"), com ícone, nome, tamanho e data de instalação. O usuário pode buscar, filtrar por tamanho e por data e ordenar por Nome, Tamanho ou Data de instalação.
2. O usuário desinstala um programa pelo ícone de lixeira da linha ou marca vários e clica em "Desinstalar (N)". Uma única confirmação lista o que será desinstalado.
3. O app executa o desinstalador oficial de cada programa, um por vez, e espera de verdade o término (incluindo processos filhos). Não força, não encerra e não silencia desinstaladores.
4. Só para os programas cuja remoção foi confirmada pelo registro, o app procura restos e mostra uma lista agrupada por programa e tipo, com confiança e motivo, toda desmarcada.
5. O usuário marca o que quer remover e confirma. Arquivos e pastas vão para a Lixeira e chaves de registro ganham backup `.reg` antes de serem apagadas. Um relatório mostra o resultado e a lista de programas é recarregada.

A segurança está no próprio código: nada é removido sem seleção explícita, itens protegidos ou de outros programas nunca são oferecidos nem removidos, e o app não interfere nas ações do Windows (sem ponto de restauração, sem encerrar processos, sem mexer em serviços).

## User Stories

### Lista de programas

1. As a usuário do Windows, I want ver todos os programas instalados ao abrir o app, so that eu saiba o que posso remover.
2. As a usuário, I want que a lista contenha os mesmos programas de "Programas e Recursos", so that eu confie que nada está faltando ou sobrando.
3. As a usuário, I want que componentes de sistema, atualizações e hotfixes não apareçam, so that a lista mostre apenas programas que faz sentido desinstalar.
4. As a usuário, I want que um programa registrado em mais de uma visão do registro apareça uma única vez, so that eu não veja duplicatas.
5. As a usuário, I want ver o ícone de cada programa, so that eu reconheça os programas rapidamente.
6. As a usuário, I want ver um ícone genérico quando o programa não tem ícone legível, so that a lista continue consistente.
7. As a usuário, I want ver o tamanho de cada programa no formato pt-BR (por exemplo "175,9 GB"), so that eu identifique o que ocupa mais espaço.
8. As a usuário, I want ver "—" quando o tamanho não puder ser determinado, so that eu não seja enganado por um valor inventado.
9. As a usuário, I want que a lista apareça imediatamente e os tamanhos sejam preenchidos aos poucos, so that eu não espere o cálculo de pastas grandes para começar a usar o app.
10. As a usuário, I want ver a data de instalação no formato dd/mm/aaaa, so that eu identifique programas antigos ou recentes.
11. As a usuário, I want ver "—" quando a data não puder ser determinada, so that eu saiba que a informação não existe.
12. As a usuário, I want que a rolagem continue fluida com centenas de programas, so that o app não pareça lento.

### Busca, filtros e ordenação

13. As a usuário, I want buscar programas pelo nome na barra de título, so that eu encontre um programa específico rapidamente.
14. As a usuário, I want filtrar por tamanho (Qualquer tamanho, < 100 MB, 100 MB–1 GB, 1–10 GB, > 10 GB), so that eu foque nos programas que ocupam mais ou menos espaço.
15. As a usuário, I want filtrar por data (Qualquer data, Últimos 7 dias, Últimos 30 dias, Últimos 6 meses, Mais de 1 ano), so that eu encontre programas instalados recentemente ou esquecidos.
16. As a usuário, I want que programas com tamanho desconhecido só apareçam quando o filtro de tamanho for "Qualquer tamanho", so that o filtro não mostre itens que não sabe classificar.
17. As a usuário, I want que programas com data desconhecida só apareçam quando o filtro de data for "Qualquer data", so that o filtro seja confiável.
18. As a usuário, I want ordenar por Nome (A→Z), Tamanho (maior primeiro) ou Data de instalação (mais recente primeiro), so that eu organize a lista do jeito mais útil.
19. As a usuário, I want que a ordenação padrão seja por Tamanho, so that os programas maiores apareçam primeiro, como no IObit.
20. As a usuário, I want ver um indicador de seleção na opção de ordenação ativa, so that eu saiba qual critério está em uso.
21. As a usuário, I want que busca e filtros se combinem, so that eu possa refinar a lista com vários critérios ao mesmo tempo.

### Painel lateral

22. As a usuário, I want ver quantos programas estão visíveis com plural correto ("1 programa encontrado", "106 programas encontrados"), so that eu tenha noção do tamanho da lista.
23. As a usuário, I want ver os 3 programas instalados mais recentemente com data relativa (Hoje, Ontem, N dias atrás), so that eu identifique instalações recentes indesejadas.
24. As a usuário, I want um botão "Desinstalar (N)" que mostra quantos programas estão selecionados, so that eu saiba o que vai acontecer ao clicar.
25. As a usuário, I want que o botão Desinstalar fique desativado sem seleção, so that eu não inicie um fluxo vazio.

### Seleção e confirmação

26. As a usuário, I want marcar vários programas por checkbox, so that eu desinstale vários de uma vez.
27. As a usuário, I want desinstalar um único programa pelo ícone de lixeira da linha, so that a remoção de um item seja rápida.
28. As a usuário, I want que a seleção continue valendo quando eu mudo busca ou filtros, so that eu possa montar a seleção em várias buscas.
29. As a usuário, I want uma única confirmação que lista todos os programas selecionados, inclusive os escondidos pelo filtro atual, so that eu nunca desinstale algo sem ver.
30. As a usuário, I want poder cancelar na confirmação sem que nada aconteça, so that um clique errado não tenha consequência.

### Desinstalação

31. As a usuário, I want que o app use o desinstalador oficial de cada programa, so that a remoção siga o que o fabricante previu.
32. As a usuário, I want que programas MSI abram a desinstalação e não a tela de reparo, so that eu não precise navegar em telas erradas.
33. As a usuário, I want que os programas sejam desinstalados um por vez, so that os desinstaladores não entrem em conflito.
34. As a usuário, I want ver o status de cada programa na fila (Aguardando, Executando, Removido, Cancelado/não confirmado, Desinstalador não encontrado, Falhou), so that eu acompanhe o progresso.
35. As a usuário, I want que o app espere o desinstalador e os processos que ele cria terminarem, so that a varredura não comece com o programa ainda sendo removido.
36. As a usuário, I want um botão "Já terminei" para um desinstalador que repassou o trabalho a outro processo (por exemplo o Steam), so that a fila não fique presa.
37. As a usuário, I want que o app nunca encerre um desinstalador por conta própria, so that o Windows e o fabricante façam seu trabalho sem interferência.
38. As a usuário, I want que o desinstalador continue rodando mesmo se o Phoenix Uninstaller fechar ou travar, so that o sistema não fique em estado inconsistente.
39. As a usuário, I want que o app considere o programa removido somente quando a entrada dele sumir do registro, so that a decisão não dependa de códigos de saída pouco confiáveis.
40. As a usuário, I want que um programa cuja desinstalação eu cancelei apareça como "Cancelado / não confirmado" e não passe pela varredura, so that arquivos de um programa ainda instalado nunca sejam listados como lixo.
41. As a usuário, I want botões "Verificar novamente" e "Ignorar" para uma desinstalação não confirmada, so that eu possa resolver casos em que o desinstalador demorou a atualizar o registro.
42. As a usuário, I want que um programa cujo desinstalador não existe mais apareça como "Desinstalador não encontrado" com a opção "Procurar restos", so that eu consiga limpar entradas órfãs.
43. As a usuário, I want que a entrada órfã de registro desse programa apareça como um resto desmarcado, so that eu decida se quero removê-la.
44. As a usuário, I want ver um aviso "Reinicialização necessária" quando o desinstalador pedir, so that eu saiba que preciso reiniciar, sem que o app reinicie o PC.
45. As a usuário, I want que a fila continue nos próximos programas quando um falhar, so that um problema não interrompa tudo.

### Varredura e revisão de restos

46. As a usuário, I want que o app procure restos automaticamente depois que a fila terminar, so that eu não precise de uma etapa extra.
47. As a usuário, I want ver restos agrupados por programa e por tipo (Pastas, Arquivos, Registro, Atalhos), so that eu entenda o que sobrou de cada programa.
48. As a usuário, I want ver para cada resto o caminho, o motivo da detecção, a confiança (Alta, Média, Baixa) e o tamanho, so that eu decida com informação.
49. As a usuário, I want que nenhum resto venha pré-marcado, so that a responsabilidade e o controle sejam meus.
50. As a usuário, I want um botão "Selecionar tudo", so that eu limpe tudo rapidamente quando confio no resultado.
51. As a usuário, I want que a pasta de instalação que sobrou seja detectada, so that o resto mais óbvio nunca passe despercebido.
52. As a usuário, I want que pastas com nome do produto ou do editor em Program Files, Common Files, ProgramData, AppData e na pasta de programas do usuário sejam detectadas, so that dados e configurações esquecidos apareçam.
53. As a usuário, I want que chaves de registro do programa em Software (HKLM/HKCU, com e sem WOW6432Node) sejam detectadas, so that o registro também fique limpo.
54. As a usuário, I want que chaves cujos valores apontam para a pasta de instalação do programa tenham confiança maior, so that ligações explícitas se destaquem.
55. As a usuário, I want que atalhos no Menu Iniciar e na Área de Trabalho que apontam para o programa removido sejam detectados, so that não sobrem atalhos quebrados.
56. As a usuário, I want que itens com nome parecido com o de outro programa instalado tenham confiança menor, so that eu seja alertado sobre possíveis confusões.
57. As a usuário, I want que itens abaixo de uma confiança mínima não apareçam, so that a lista não fique poluída com ruído.
58. As a usuário, I want ver "Nenhum resto encontrado" quando não houver restos, so that eu saiba que o programa saiu por completo.
59. As a usuário, I want que a interface continue respondendo durante a varredura, so that o app não pareça travado.

### Segurança

60. As a usuário, I want que o app nunca ofereça a raiz de uma unidade, a pasta do Windows ou as próprias pastas Program Files, ProgramData, perfil do usuário, AppData, Menu Iniciar, Área de Trabalho, Documentos ou Downloads, so that eu não consiga apagar algo crítico por engano.
61. As a usuário, I want que o app nunca ofereça raízes de hives, HKLM\SOFTWARE, chaves da Microsoft, Classes, Policies, a raiz WOW6432Node, a raiz Uninstall ou CurrentControlSet, so that o registro do sistema fique intocado.
62. As a usuário, I want que o app nunca ofereça uma pasta que é, contém ou está dentro da pasta de instalação de outro programa instalado, so that eu não quebre outros programas.
63. As a usuário, I want que a varredura não siga junctions nem links simbólicos, so that um link não leve a varredura para dados alheios.
64. As a usuário, I want que remover um junction apague só o link e não o destino, so that meus dados reais fiquem preservados.
65. As a usuário, I want que cada item seja verificado de novo no momento da remoção, so that uma mudança desde a varredura não cause uma remoção indevida.
66. As a usuário, I want que o app use o caminho exato do executável do desinstalador, sem deixar o Windows adivinhar caminhos com espaços, so that um executável plantado não seja executado no lugar do desinstalador.

### Remoção e relatório

67. As a usuário, I want uma confirmação final antes de remover os restos marcados, so that eu tenha uma última chance de revisar.
68. As a usuário, I want que arquivos e pastas removidos vão para a Lixeira, so that eu possa recuperá-los.
69. As a usuário, I want que cada chave de registro tenha backup `.reg` antes de ser apagada, so that eu possa restaurá-la com dois cliques.
70. As a usuário, I want que uma falha ao remover um item não impeça a remoção dos outros, so that a limpeza seja feita ao máximo.
71. As a usuário, I want um relatório com os itens removidos, os que falharam com o motivo e onde ficam os backups, so that eu saiba exatamente o que aconteceu.
72. As a usuário, I want voltar à lista de programas recarregada depois do relatório, so that eu veja o estado atual do sistema.

### Aplicativo e build

73. As a usuário, I want que o app peça elevação (UAC) ao abrir, so that ele consiga remover restos em áreas do sistema e executar desinstaladores que exigem administrador.
74. As a usuário, I want uma janela escura com destaque verde, barra de título própria e busca centralizada, so that a experiência lembre o IObit que eu prefiro.
75. As a usuário, I want que todos os textos estejam em pt-BR, com plural correto, so that o app seja natural para mim.
76. As a desenvolvedor, I want um perfil de release equilibrado (thin LTO, codegen-units padrão, opt-level 3, sem símbolos), so that o app seja rápido sem tornar o build extremamente lento.
77. As a desenvolvedor, I want que as dependências de UI sejam otimizadas no perfil dev, so that rodar em desenvolvimento não seja lento enquanto meu código compila rápido.
78. As a desenvolvedor, I want que o toolchain do Rust esteja fixado no projeto, so that todos usem a versão que compila o GPUI Kit.
79. As a desenvolvedor, I want que a lógica do Windows fique em um crate sem dependência de UI, so that mudanças na UI não recompilem o core e o core seja testável sem janela.

## Implementation Decisions

### Estrutura e stack

- Workspace Cargo com dois crates: um core (biblioteca, sem dependência de UI) com inventário, desinstalação, varredura, guard e remoção; e um app (binário `phoenix-uninstaller`) com a UI em GPUI.
- UI com o crate `gpui-kit` 0.13 (baseado em GPUI do Zed, publicado como `gpui-pre 0.3.16`), usando seus componentes de tabela virtualizada, checkbox, menus suspensos, diálogos e barra de título. Fixar a versão e versionar o lockfile, porque a API é pré-1.0; atualizar `gpui-kit` e `gpui-pre` sempre juntos.
- Toolchain fixado em Rust 1.100.1 MSVC, porque o `gpui-kit` exige Rust ≥ 1.100 (o `stable` padrão desta máquina é 1.99).
- Acesso ao Windows pelos crates oficiais `windows` (processos, Job Objects, shell, COM: `IFileOperation`, `IShellLink`, extração de ícones) e `windows-registry`. Similaridade de nomes com `strsim`. Manifesto e ícone embutidos via `winresource` no script de build do app.
- Manifesto com `requireAdministrator`. Subsistema `windows` no binário.
- Trabalho pesado (inventário, tamanhos, ícones, varredura, remoção) roda no executor de segundo plano do GPUI; sem tokio.
- Perfil release: `opt-level = 3`, `lto = "thin"`, `codegen-units = 16`, `debug = false`, `strip = "symbols"`. Sem LTO completo nem `codegen-units = 1`.
- Perfil dev: overrides de `opt-level = 3` para os pacotes que o GPUI Kit documenta (`gpui-pre`, `gpui-pre-platform`, `gpui-component`, `gpui-kit`, `gpui-kit-assets`, `taffy`, `rustybuzz`, `ttf-parser`), sem otimizar proc-macros.
- O BCU (Apache-2.0) serve de referência de estudo. As heurísticas são reimplementadas, sem copiar código; se alguma lista ou constante for portada literalmente, incluir atribuição em `NOTICE`.

### Ambiente (seam do core)

- Toda função pública do core recebe um **Ambiente**: as raízes de registro de desinstalação, as raízes `Software` de registro, as pastas conhecidas (Program Files, Common Files, ProgramData, AppData Roaming/Local/LocalLow, pasta de programas do usuário, Menu Iniciar, Área de Trabalho, perfil, Windows) e a pasta de backups.
- Em produção, o Ambiente é montado a partir do sistema real (Known Folders e hives reais, nas visões de 64 e 32 bits). Nos testes, aponta para uma chave sob `HKCU\Software\PhoenixUninstallerTests` e para uma pasta temporária.

### Inventário

- Lê as chaves Uninstall de HKLM (visões 64 e 32 bits) e de HKCU.
- Remove duplicatas da mesma entrada entre visões.
- Esconde entradas sem `DisplayName` ou sem `UninstallString`, com `SystemComponent=1`, com `ParentKeyName`, ou com `ReleaseType` igual a Update, Hotfix ou Security Update.
- Cada **Programa instalado** expõe: identificador estável (chave de registro + visão), nome, editor, versão, pasta de instalação, data de instalação opcional, tamanho opcional com sua origem (calculado ou estimado), origem do ícone, comando de desinstalação resolvido e chave de registro.
- Data: `InstallDate` (AAAAMMDD); se ausente ou inválida, a data da última escrita da chave.
- Tamanho: se a pasta de instalação existe, soma recursiva em segundo plano, sem seguir reparse points (checar o atributo de reparse point explicitamente); senão `EstimatedSize` (KB); senão desconhecido.
- Ícone: `DisplayIcon` (`caminho,índice`) → executável do desinstalador → ícone genérico. Convertido em imagem em memória para o GPUI, com cache por origem.

### Comando de desinstalação

- O `UninstallString` é interpretado para obter o caminho exato do executável mais os argumentos, tratando caminhos com aspas, sem aspas e com espaços (o maior prefixo existente terminado em `.exe`).
- O processo é sempre criado com o caminho do executável passado explicitamente, nunca deixando o Windows adivinhar.
- MSI (`WindowsInstaller=1` ou `MsiExec` com `/I{GUID}` ou `/X{GUID}`): executar `msiexec.exe` do System32 com `/X{GUID}`.
- Executável inexistente → resultado "Desinstalador não encontrado", sem tentar executar.

### Execução da desinstalação

- Fila sequencial. Antes de cada item, grava uma **Fotografia do programa** (nome, editor, pasta de instalação, pasta do executável do desinstalador e pasta do ícone quando não são pastas genéricas como System32, Windows\Installer ou temp, chave de registro e GUID MSI), usada depois pela varredura.
- O processo é criado suspenso, associado a um Job Object e só então liberado. O job **não** usa encerrar-ao-fechar.
- O término é detectado quando o job fica sem processos ativos e não há processos rodando a partir da pasta de instalação. Há ainda o comando manual "Já terminei". Sem timeout; o app nunca encerra processos.
- O resultado é decidido pela presença da entrada no registro:
  - Entrada ausente → **Removido**.
  - Entrada presente → **Cancelado / não confirmado**, com o código de saída informativo (MSI 1602, NSIS 1/2 etc.). Ações: Verificar novamente, Ignorar.
  - Executável ausente ou MSI 1605 → **Desinstalador não encontrado**. Ação: Procurar restos; a entrada órfã de registro vira um resto.
  - Códigos 3010/1641 com entrada ausente → **Removido** com a marca "Reinicialização necessária".
  - Erro ao iniciar o processo → **Falhou**, com o motivo.
- A fila emite eventos de progresso por item para a UI e segue para o próximo item em qualquer resultado.

### Varredura de restos

- Entrada: Fotografia do programa + lista dos outros programas instalados + Ambiente. Saída: lista de **Restos**, cada um com tipo (Pasta, Arquivo, Chave de registro, Atalho), localização, confiança (Alta, Média, Baixa), motivo legível e tamanho (para arquivos e pastas).
- Pastas: o que sobrou da pasta de instalação (confiança alta), mais as pastas conhecidas da v1, com profundidade ≤ 2 (padrão Editor\Produto).
- Registro: raízes Software de HKLM/HKCU, com e sem WOW6432Node, profundidade ≤ 2, pulando `Microsoft`, `Windows`, `Classes`, `Clients` e `RegisteredApplications`. Chaves com valores que apontam para dentro da pasta de instalação recebem o bônus de ligação explícita.
- Atalhos: `.lnk` do Menu Iniciar e da Área de Trabalho (usuário e públicos) cujo destino está na pasta de instalação, ou cujo destino não existe e cujo nome corresponde ao produto.
- Pontuação no modelo do BCU:
  - nome idêntico ao produto > nome parecido;
  - itens mais rasos pontuam mais;
  - item diretamente dentro de uma pasta conhecida e pasta-pai igual ao editor ganham bônus;
  - nomes com até 4 caracteres nunca correspondem;
  - o nome do editor é removido do nome do produto antes de uma segunda comparação;
  - itens cujo nome bate com outro programa instalado são penalizados.
  Itens abaixo do mínimo não são retornados. A pontuação numérica é convertida em três faixas de confiança.
- A varredura não segue reparse points e filtra tudo pelo guard antes de retornar.

### Guard

- Um único módulo usado pela varredura e de novo pela remoção.
- Recusa caminhos que sejam: raiz de unidade; dentro de `%WINDIR%`; iguais às raízes de Program Files, Program Files (x86), Common Files, ProgramData, perfil do usuário, AppData Roaming/Local/LocalLow, Menu Iniciar, Área de Trabalho e pastas de usuário conhecidas (Documentos, Downloads, Imagens, Músicas, Vídeos).
- Recusa caminhos iguais à pasta de instalação de outro programa instalado, que a contenham ou que estejam dentro dela.
- Recusa chaves que sejam: raízes de hive, `HKLM\SOFTWARE`, `…\Microsoft` e descendentes, `Classes`, `Policies`, a raiz `WOW6432Node`, a raiz `…\Uninstall` (as subchaves de entradas órfãs são permitidas) e `SYSTEM\CurrentControlSet`.
- A comparação de caminhos é normalizada (sem diferenciar maiúsculas e minúsculas, separadores e barra final unificados).

### Remoção

- Entrada: Restos selecionados + Ambiente. Saída: **Relatório de remoção**, com o resultado por item (removido, já não existia, recusado pelo guard, falhou com motivo) e o local dos backups.
- Por item: confere de novo a existência e o guard. Arquivos e pastas → Lixeira, com reparse points removidos como link. Chaves → exportadas para `.reg` em uma pasta de backups com data dentro da pasta de dados local do app, e depois apagadas.
- Uma falha não interrompe os demais itens.

### UI

- **Modelo de estado puro** (sem GPUI), dono de: texto de busca, filtro de tamanho, filtro de data, ordenação, conjunto de seleção (por identificador, persistente entre filtros), lista visível derivada, contador, os 3 mais recentes e a máquina de estados do fluxo:
  Programas → Confirmação de desinstalação → Fila → Revisão de restos → Confirmação de remoção → Relatório → Programas (recarregado).
  O modelo recebe "agora" como parâmetro para os filtros de data e as datas relativas.
- Faixas de tamanho: < 100 MB, 100 MB–1 GB, 1–10 GB, > 10 GB. Faixas de data: últimos 7 dias, 30 dias, 6 meses, mais de 1 ano. Desconhecidos só passam pelo filtro "Qualquer". Ordenação padrão: Tamanho decrescente, com desconhecidos no fim.
- A UI é uma camada fina sobre esse modelo: lista virtualizada (checkbox, ícone, nome, tamanho, data, lixeira), barra de título própria com busca, menus de filtro e ordenação, painel direito (contador, "Instalado recentemente", "Desinstalar (N)"), diálogos de confirmação, telas de fila, revisão e relatório.
- Formatação pt-BR: vírgula decimal, unidades B/KB/MB/GB/TB, datas dd/mm/aaaa, datas relativas (Hoje, Ontem, N dias atrás) e plural flexionado pela quantidade em todos os contadores.
- Tema escuro com destaque verde, inspirado no IObit, com identidade visual própria (sem logo ou ícones do IObit).

## Testing Decisions

- Bons testes verificam comportamento externo pelas costuras públicas, não detalhes internos. São determinísticos, isolados, rodam sem elevação e não tocam programas reais do usuário.
- Duas costuras de teste, confirmadas com o usuário:
  1. **API pública do core com Ambiente configurável.**
     - Inventário contra uma árvore Uninstall falsa em `HKCU\Software\PhoenixUninstallerTests`: entradas ocultas, duplicatas, `InstallDate` válida/inválida/ausente, origem do tamanho, resolução do comando (aspas, espaços, MSI `/I`→`/X`, executável ausente).
     - Execução da desinstalação com um binário auxiliar "falso desinstalador" que cria um processo filho, sai antes dele e apaga a própria chave de teste. Prova que a fila espera o filho e decide pelo registro. Também cobre as variantes "não apaga a chave" (→ não confirmado) e "executável ausente" (→ desinstalador não encontrado).
     - Varredura contra uma pasta temporária e uma chave Software de teste: correspondência exata e aproximada, nomes curtos, penalidade de nome parecido com outro programa, bônus de ligação explícita, atalhos, limite de profundidade, não seguir junctions.
     - Guard: cada classe de caminho e chave protegida e as relações com a pasta de instalação de outro programa.
     - Remoção: junction criado com `mklink /J` (sem elevação) removido sem apagar o destino; re-validação recusando um item que virou protegido; falha isolada não interrompendo os demais; backup `.reg` gerado antes de apagar a chave de teste.
  2. **Modelo de estado da UI (puro).** Busca, faixas de tamanho e data (incluindo desconhecidos), cada ordenação, persistência da seleção entre filtros, contador com plural, os 3 mais recentes com datas relativas a partir de um "agora" fixo, e todas as transições da máquina de estados do fluxo (incluindo cancelamento nas confirmações e itens não confirmados que não geram revisão).
- A renderização GPUI é verificada manualmente na janela real. O fim a fim é verificado manualmente no Windows Sandbox com instaladores MSI, NSIS e Inno e com uma entrada do Steam.
- Não existe prior art no repositório (projeto novo). Os testes de integração do core são o padrão a seguir.

## Out of Scope

- Abas Bundleware, Programas Registrados, Programas Grandes e Usado com Pouca Frequência; filtro por unidade; barra lateral de ferramentas; selo PRO.
- Desinstalação silenciosa (`QuietUninstallString`), ponto de restauração, encerramento forçado ou timeout de desinstaladores.
- Apps da Microsoft Store (MSIX/UWP), recursos do Windows e atualizações do sistema.
- Varredura de serviços, tarefas agendadas, regras de firewall, registros COM, Prefetch, AppCompat, logs de eventos e entradas de inicialização.
- Tema claro, outros idiomas, instalador, assinatura de código, atualização automática.
- Suporte a Windows anterior ao 10 e a arquiteturas que não sejam x64.

## Further Notes

- Pré-requisitos de ambiente verificados nesta máquina: VS 2026 Community com VC++ está instalado. O CMake não está no PATH (o GPUI Kit exige no Windows) e o `stable` padrão é Rust 1.99. Ambos devem ser resolvidos antes da primeira compilação; o toolchain fixado no projeto cobre o Rust.
- Com o manifesto `requireAdministrator`, `cargo run` exige um terminal elevado. Os testes do core não dependem de elevação.
- Premissa: o usuário eleva com a própria conta de administrador. Se um usuário comum elevar com outra conta, o HKCU visto passa a ser o do administrador, e programas instalados só para o usuário original podem não aparecer.
- Pendências que não bloqueiam: licença do Phoenix Uninstaller, logo e ícone do app.
- Referências de estudo no BCU: os buscadores de restos em pastas e em registro, os geradores de confiança e a lógica de espera da desinstalação em massa.
