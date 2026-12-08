# 07: Remoção, backup e relatório

**Fonte:** `../spec.md` — histórias 64, 65, 67–72; decisão "Remoção".

**O que entregar:** o usuário confirma a remoção dos restos marcados; arquivos/pastas vão para a Lixeira, chaves ganham backup `.reg` e são apagadas, tudo re-verificado pelo guard; um relatório mostra o resultado e a lista volta recarregada.

**Bloqueado por:** 06.

**Status:** ready-for-agent

## Critérios de aceite
- [ ] Re-validação de existência e guard por item.
- [ ] Lixeira para arquivos/pastas; reparse point removido como link (teste com junction).
- [ ] Backup `.reg` antes de apagar chave (teste).
- [ ] Falha isolada não interrompe os demais.
- [ ] Relatório e retorno à lista recarregada.

## Evidências de implementação
