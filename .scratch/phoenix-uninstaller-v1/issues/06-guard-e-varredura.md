# 06: Guard, varredura de restos e revisão

**Fonte:** `../spec.md` — histórias 42, 43, 46–63; decisões "Varredura de restos", "Guard".

**O que entregar:** depois da fila, os programas removidos (ou órfãos via "Procurar restos") passam pela varredura; a tela de revisão mostra restos agrupados por programa e tipo, com caminho, motivo, confiança e tamanho, todos desmarcados, com "Selecionar tudo" e "Nenhum resto encontrado".

**Bloqueado por:** 05.

**Status:** implemented

## Critérios de aceite
- [x] Guard recusa caminhos/chaves protegidos e relações com a pasta de outro programa; comparação normalizada.
- [x] Buscadores de pastas, registro e atalhos com pontuação no modelo do BCU e confiança mínima.
- [x] Não segue reparse points.
- [x] Entrada órfã de Uninstall listada como resto para "Desinstalador não encontrado".
- [x] Testes do guard e da varredura em pasta temporária e chave de teste.

## Evidências de implementação

- `cargo test -p phoenix-core --test guard`: 6 testes passam (raiz de unidade, Windows, cada pasta conhecida, ancestral de pasta conhecida, normalização de caixa/separador/barra final, pasta de outro programa e seus pais/filhos, chaves protegidas absolutas e relativas às raízes, entradas de desinstalação permitidas só nas raízes do Ambiente).
- `cargo test -p phoenix-core --test leftovers`: 11 testes passam (pasta de instalação Alta com tamanho, nomes exatos em AppData/ProgramData e Editor\Produto, aproximado Baixa e nome curto ignorado, penalidade por outro programa, chaves por nome e por referência explícita, Microsoft ignorada, atalhos para o programa e quebrados, não segue junction, entrada órfã, pasta de outro programa recusada, itens aninhados reportados uma vez, pasta do desinstalador só quando pertence ao programa).
- `cargo test -p phoenix-app --test flow`: 12 testes passam (5 novos de revisão: varredura só com a fila resolvida, nada a varrer mantém a fila, agrupamento por programa/tipo sem seleção, seleção individual e "Selecionar tudo", varredura vazia concluída).
- Janela debug: fila com três demos → revisão automática com pasta de instalação, pasta do Menu Iniciar, pasta em Roaming, chave com referência explícita e entrada órfã do "Desinstalador não encontrado", tudo desmarcado.
- Decisão (achado na execução real): a pasta do desinstalador/ícone fora da pasta de instalação só é oferecida quando tem o nome do programa ou um GUID; antes, a pasta `target\debug` do desinstalador de teste (7,2 GB) aparecia como resto.
