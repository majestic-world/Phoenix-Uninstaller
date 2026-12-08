# 03: Busca, filtros, ordenação, seleção e painel lateral

**Fonte:** `../spec.md` — histórias 13–26, 28, 75; decisão "UI" (modelo de estado puro).

**O que entregar:** o usuário busca, filtra por tamanho e data, ordena por Nome/Tamanho/Data, marca programas e vê o painel com contador, recentes e "Desinstalar (N)".

**Bloqueado por:** 02.

**Status:** implemented

## Critérios de aceite
- [x] Modelo de estado puro com busca, faixas de tamanho/data (desconhecidos só em "Qualquer"), ordenação (padrão Tamanho desc., desconhecidos no fim), seleção persistente.
- [x] Contador com plural, 3 mais recentes com data relativa a partir de um "agora" injetado.
- [x] Barra de título com busca, menus de filtro/ordenação com indicador, checkbox por linha, botão desativado sem seleção.
- [x] Testes do modelo de estado.

## Evidências de implementação

- `cargo test -p phoenix-app --test program_list`: 11 testes passam (ordenação padrão e alternativas, busca, faixas de tamanho/data com desconhecidos, combinação, seleção persistente, recarga, botão, contador com plural, recentes relativos).
- Janela debug: 105 programas (mesma contagem de uma consulta PowerShell com as mesmas regras), menu de ordenação com indicador, filtro "Últimos 7 dias" + busca "code" → "1 programa encontrado", seleção mantida em "Desinstalar (2)".
