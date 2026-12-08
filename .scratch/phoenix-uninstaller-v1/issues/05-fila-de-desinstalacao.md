# 05: Confirmação e fila de desinstalação

**Fonte:** `../spec.md` — histórias 27, 29–45, 66; decisões "Execução da desinstalação", "UI" (máquina de estados).

**O que entregar:** o usuário confirma uma vez e o app executa os desinstaladores oficiais em fila, esperando filhos via Job Object, decidindo o resultado pelo registro e mostrando o status por programa, com "Já terminei", "Verificar novamente" e "Ignorar".

**Bloqueado por:** 03.

**Status:** ready-for-agent

## Critérios de aceite
- [ ] Fotografia do programa gravada antes de executar.
- [ ] Processo criado suspenso, associado a Job sem kill-on-close, com caminho explícito.
- [ ] Término = job vazio e nenhum processo da pasta de instalação; "Já terminei" encerra a espera; sem timeout.
- [ ] Resultados: Removido (+ reinicialização 3010/1641), Cancelado/não confirmado, Desinstalador não encontrado (inclui 1605), Falhou.
- [ ] Teste com falso desinstalador (filho que sobrevive ao pai; variantes sem apagar a chave e executável ausente).
- [ ] Máquina de estados do fluxo testada (confirmação, cancelamento, fila).

## Evidências de implementação
