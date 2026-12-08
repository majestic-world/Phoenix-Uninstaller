# 07: Remoção, backup e relatório

**Fonte:** `../spec.md` — histórias 64, 65, 67–72; decisão "Remoção".

**O que entregar:** o usuário confirma a remoção dos restos marcados; arquivos/pastas vão para a Lixeira, chaves ganham backup `.reg` e são apagadas, tudo re-verificado pelo guard; um relatório mostra o resultado e a lista volta recarregada.

**Bloqueado por:** 06.

**Status:** implemented

## Critérios de aceite
- [x] Re-validação de existência e guard por item.
- [x] Lixeira para arquivos/pastas; reparse point removido como link (teste com junction).
- [x] Backup `.reg` antes de apagar chave (teste).
- [x] Falha isolada não interrompe os demais.
- [x] Relatório e retorno à lista recarregada.

## Evidências de implementação

- `cargo test -p phoenix-core --test removal`: 6 testes passam (só os selecionados vão para a Lixeira, junction removida como link com destino preservado, itens já inexistentes, revalidação pelo guard recusando pasta de programa instalado/pasta conhecida/chave protegida, backup `.reg` com os valores antes de apagar só a chave escolhida, arquivo bloqueado falha sem impedir o próximo).
- `cargo test -p phoenix-app --test flow`: 15 testes passam (3 novos: remoção exige seleção e confirmação e o cancelamento mantém a seleção; relatório encerra o fluxo; resumo flexionado por quantidade e rótulos de resultado).
- Janela debug, fluxo completo com demos em HKCU: Selecionar tudo → "Remover 5 itens?" → "Limpeza concluída" com 5 itens removidos, aviso da Lixeira e pasta de backups; Concluir volta à lista recarregada. Dados de demonstração e a pasta de backups do teste foram apagados em seguida.
- Junction: `Metadata::is_dir` é falso para junctions; a remoção usa o atributo de diretório para remover o link com `remove_dir`.
- Os testes agora apagam a chave pai `HKCU\Software\PhoenixUninstallerTests` quando o último teste termina.
