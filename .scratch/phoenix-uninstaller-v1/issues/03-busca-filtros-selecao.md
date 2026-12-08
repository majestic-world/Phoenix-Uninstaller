# 03: Busca, filtros, ordenação, seleção e painel lateral

**Fonte:** `../spec.md` — histórias 13–26, 28, 75; decisão "UI" (modelo de estado puro).

**O que entregar:** o usuário busca, filtra por tamanho e data, ordena por Nome/Tamanho/Data, marca programas e vê o painel com contador, recentes e "Desinstalar (N)".

**Bloqueado por:** 02.

**Status:** ready-for-agent

## Critérios de aceite
- [ ] Modelo de estado puro com busca, faixas de tamanho/data (desconhecidos só em "Qualquer"), ordenação (padrão Tamanho desc., desconhecidos no fim), seleção persistente.
- [ ] Contador com plural, 3 mais recentes com data relativa a partir de um "agora" injetado.
- [ ] Barra de título com busca, menus de filtro/ordenação com indicador, checkbox por linha, botão desativado sem seleção.
- [ ] Testes do modelo de estado.

## Evidências de implementação
