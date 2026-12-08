# 06: Guard, varredura de restos e revisão

**Fonte:** `../spec.md` — histórias 42, 43, 46–63; decisões "Varredura de restos", "Guard".

**O que entregar:** depois da fila, os programas removidos (ou órfãos via "Procurar restos") passam pela varredura; a tela de revisão mostra restos agrupados por programa e tipo, com caminho, motivo, confiança e tamanho, todos desmarcados, com "Selecionar tudo" e "Nenhum resto encontrado".

**Bloqueado por:** 05.

**Status:** ready-for-agent

## Critérios de aceite
- [ ] Guard recusa caminhos/chaves protegidos e relações com a pasta de outro programa; comparação normalizada.
- [ ] Buscadores de pastas, registro e atalhos com pontuação no modelo do BCU e confiança mínima.
- [ ] Não segue reparse points.
- [ ] Entrada órfã de Uninstall listada como resto para "Desinstalador não encontrado".
- [ ] Testes do guard e da varredura em pasta temporária e chave de teste.

## Evidências de implementação
