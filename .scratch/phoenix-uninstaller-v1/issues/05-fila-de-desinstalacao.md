# 05: Confirmação e fila de desinstalação

**Fonte:** `../spec.md` — histórias 27, 29–45, 66; decisões "Execução da desinstalação", "UI" (máquina de estados).

**O que entregar:** o usuário confirma uma vez e o app executa os desinstaladores oficiais em fila, esperando filhos via Job Object, decidindo o resultado pelo registro e mostrando o status por programa, com "Já terminei", "Verificar novamente" e "Ignorar".

**Bloqueado por:** 03.

**Status:** implemented

## Critérios de aceite
- [x] Fotografia do programa gravada antes de executar.
- [x] Processo criado suspenso, associado a Job sem kill-on-close, com caminho explícito.
- [x] Término = job vazio e nenhum processo da pasta de instalação; "Já terminei" encerra a espera; sem timeout.
- [x] Resultados: Removido (+ reinicialização 3010/1641), Cancelado/não confirmado, Desinstalador não encontrado (inclui 1605), Falhou.
- [x] Teste com falso desinstalador (filho que sobrevive ao pai; variantes sem apagar a chave e executável ausente).
- [x] Máquina de estados do fluxo testada (confirmação, cancelamento, fila).

## Evidências de implementação

- `cargo test -p phoenix-core --test uninstall`: 7 testes passam (espera o filho que sobrevive ao pai e confirma pelo registro; entrada mantida → não confirmado com 1602; 3010 → reinicialização; desinstalador ausente nunca executado; "Já terminei" para a espera sem matar o processo; fotografia sem pastas genéricas; fotografia com pastas relacionadas e GUID).
- `cargo test -p phoenix-app --test flow`: 7 testes passam (pedido vazio, confirmação/cancelamento, um por vez em ordem, falha não interrompe, não confirmado aguarda decisão, desinstalador ausente → procurar/ignorar, rótulos pt-BR).
- Janela debug com três entradas de demonstração em HKCU: confirmação com 3 programas, "Executando" com "Já terminei", depois Removido / Cancelado (código 1602) com Verificar novamente e Ignorar / Desinstalador não encontrado com Procurar restos e Ignorar; Concluir volta à lista recarregada sem o programa removido.
- Decisão: a pasta temporária entrou no Ambiente (`KnownFolders::temp`) para a fotografia ignorar pastas genéricas também nos testes.
