# Apps por canal
**Autor:** Evandro · **Data:** 2026-12-14 · **Porte:** médio · **Status:** em execução

## 1. Objetivo
O usuário escolhe em qual canal (Jogo, Chat, Mídia, Aux) cada programa toca, e o equalizador daquele canal passa a valer para ele. Ex.: o Chrome em Mídia, ou em Jogo. Hoje o programa toca onde o Windows mandar (o padrão é o Jogo).

## 2. Escopo
- Dentro:
  - `ressoa-win`: escolher o dispositivo de saída de um processo pela mesma API que o Mixer de volume do Windows usa (`Windows.Media.Internal.AudioPolicyConfig`, `SetPersistedDefaultAudioEndpoint`, papéis Console e Multimídia). O Windows guarda a escolha por programa e a aplica nas próximas aberturas.
  - Configuração: `[apps]` com nome do programa (o mesmo de `active_apps`, sem `.exe`) para canal.
  - Interface: gaveta "Apps por canal" com os programas que têm som no Ressoa (tocando ou pausados) e os já escolhidos, cada um com Jogo, Chat, Mídia e Aux; o "Tocando:" da Origem e um atalho da faixa da gaveta abrem essa gaveta.
  - Reconciliação: com a janela aberta, se um programa escolhido aparece em outro canal, o worker de áudio aplica de novo.
- Fora: ícone do programa, regras por janela ou aba do navegador, o microfone (entrada por programa), aplicar com a interface fechada além do que o Windows já guarda.

## 3. Critérios de aceite
- CA1: Escolher Mídia para um programa que toca faz ele aparecer na Origem da Mídia em até 3 s, sem reiniciar o programa. → prova com um processo de teste tocando silêncio (nunca som audível: o Evandro pode estar em chamada).
- CA2: A escolha fica gravada em `[apps]` e vale depois de fechar e abrir o programa. → teste da configuração + prova com o processo de teste aberto de novo.
- CA3: O nome do dispositivo passado ao Windows segue o formato que a API exige (`\\?\SWD#MMDEVAPI#<id>#{e6327cad-dcec-4949-ae8a-991e976a79d2}` para saída). → teste da função pura.
- CA4: Portões do `AGENTS.md`.

## 4. Contexto verificado
- `crates/ressoa-win/src/sessions.rs:32` (`active_apps`, nomes sem pid).
- `crates/ressoa-ui/src/audio.rs` (`read_apps` a cada 2 s, `ids` de cada canal).
- `crates/ressoa-ui/src/screens/drawer.rs` (modos da gaveta), `flow_origin.rs` (o "Tocando:").

## 5. Desenho
- `ressoa_win::app_route::set_output(pid: u32, endpoint_id: &str) -> Result<()>`, com a interface não documentada declarada pela tabela de métodos do Windows 11 (referência: EarTrumpet, licença MIT, `AudioPolicyConfigFactory`).
- `sessions` passa a devolver também o pid de cada programa (uma função, usada pelos dois).

## 6. Riscos
- API não documentada: se o Windows mudar a tabela, `set_output` devolve erro e a interface mostra a mensagem; nada mais quebra.

## 7. Registro
