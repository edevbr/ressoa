# Interface em fluxo de sinal
**Autor:** Evandro · **Data:** 2026-12-14 · **Porte:** grande · **Status:** em execução (aprovada pelo Evandro em 2026-12-14)

## 1. Objetivo
Trocar as quatro abas por uma tela só com o caminho do som (Origem, Tratamento, Mistura, Destino) e uma gaveta de detalhe embaixo. A tela também passa a mostrar o que o motor já faz e a interface não mostra: cadeia de voz, 7.1 virtual e Super Stereo. Mockup aprovado: `frente-2-v2.html` da rodada de 14/12.

## 2. Escopo
- Dentro:
  - Tela única com uma linha por canal (Jogo, Chat, Mídia, Aux, Microfone), cabos na cor do canal, ChatMix entre Jogo e Chat, bloco do Fone com som espacial e lista de fones, Proteção com o cabo da transmissão de tela, microfone virtual com os apps que o usam.
  - Gaveta com quatro modos: Equalizador, Presets, Cadeia de voz, Fones (este só na janela estreita).
  - Cadeia de voz nas 9 etapas, na ordem real; liga e desliga de cada etapa; o parâmetro principal de cada uma; presets do G HUB e da comunidade; lista de microfones; Microfone de passagem.
  - Nomes dos apps que tocam em cada canal e dos que usam o microfone virtual (nome do executável sem `.exe`).
  - Barra de estado: motor, fone em uso, atraso, Latência alvo (abre o ajuste), falhas (abre a tabela de contadores de hoje), desligar e ligar o motor.
  - Janela: começa em 1280 x 800, mínimo 1040 x 680. Abaixo de 1200 px de largura a lista de fones sai da coluna Destino e vira o botão "Fones de saída", que abre a gaveta Fones.
  - `--aba` vira `--gaveta equalizador|presets|voz|fones`.
- Fora: arrastar para reordenar (continua com subir e descer); parâmetros finos da voz (ataque, soltura, hold, largura, sensibilidade, ganho antes e depois do compressor), que vêm do preset; salvar preset de voz próprio; escolher pelo Ressoa para qual canal cada app manda o som; tema claro; animação dos cabos.

## 3. Critérios de aceite
- CA1: A janela abre no diagrama, sem abas, e cada controle está no lugar mostrado no mockup aprovado. → captura sem foco de cada gaveta (`abrir-atras.ps1 -Argumentos '--sem-foco --gaveta <modo>'`) comparada ao mockup.
- CA2: Volume, mudo, ChatMix, preset, EQ, liga e desliga de canal, fones, proteção, passagem, 7.1, Super Stereo e latência gravam a configuração pelo `ConfigSync` de hoje, e o motor aplica. → testes do `ressoa-ui` + `ressoa.exe status` depois de mexer.
- CA3: Aplicar um preset de voz pela gaveta grava o mesmo `input.voice` que `ressoa mic-preset <nome>`. As etapas aparecem na ordem de `VoiceChain::new`. → teste que compara as duas configurações + teste da ordem.
- CA4: Um app que começa a tocar num canal aparece na Origem em até 3 s; o próprio Ressoa e os sons do sistema não aparecem; sem app, "Nenhum app tocando". → teste da função de nomes + prova com um vídeo tocando em "Ressoa Mídia".
- CA5: Com o motor parado, cabos e medidores ficam apagados e a barra mostra "Motor parado" e "Ligar o motor". Com a proteção desligada, o cabo da transmissão encosta no do fone e aparece o aviso. → capturas.
- CA6: Parada, sem mexer, a interface gasta no máximo 0,5 ponto de CPU a mais que hoje; os nomes dos apps são lidos a cada 2 s, só com a janela aberta. → `thread-cpu.ps1` antes e depois.
- CA7: `cargo test`, `clippy -D warnings`, `fmt --check`, `cyclomatic --max 10` e `cargo deny` passam.

## 4. Contexto verificado
- `crates/ressoa-ui/src/app.rs:22`: `Tab` com as quatro abas; `screens/mod.rs:16` (`show_tab`) e `screens/topbar.rs:31` desenham a navegação.
- `screens/eq.rs:52`, `eq_graph.rs:248`, `eq_table.rs:88`: equalizador, reaproveitado na gaveta.
- `screens/presets.rs:141`: grade de capas com busca, reaproveitada na gaveta.
- `screens/devices.rs:16` e `:75` (`shift`): listas de prioridade com subir e descer.
- `screens/chatmix.rs:208`: ChatMix. `hslider.rs`: slider horizontal para os volumes.
- `audio.rs:398` (`rescan`): o worker já liga cada canal ao seu endpoint virtual; é ali que os nomes dos apps são lidos.
- `crates/ressoa-win/src/sessions.rs:8`: `active_sessions` só conta as sessões, sem nome.
- `crates/ressoa-config/src/voice.rs:246` (`VoiceSettings`), `mic_presets.rs:126` (`library_with_user`) e `:193` (`apply`).
- `crates/ressoa-dsp/src/voice/mod.rs:3`: ordem real: ganho de entrada, passa-altas, anti-estalo, redução de ruído, porta, compressor, EQ de 3 bandas, redutor de sibilância, limitador.
- `crates/ressoa-config/src/model.rs:117` e `:120`: `spatial.surround` e `spatial.super_stereo`.
- `crates/ressoa-ui/src/main.rs:26-27`: tamanho da janela.

## 5. Desenho
- `ressoa_win::sessions::active_apps(id: &str) -> Result<Vec<String>>`: sessões ativas, nome do executável sem `.exe`, sem repetir, sem o processo do Ressoa e sem a sessão de sistema (pid 0).
- `screens/flow_layout.rs`: função pura `compute(avail: Rect, narrow: bool) -> FlowLayout` com os retângulos das colunas, linhas e pontos dos cabos (testável, como `mixer_layout::compute`).
- `screens/flow.rs` desenha o diagrama; `screens/drawer.rs` cuida da gaveta e dos modos; `screens/voice.rs` desenha a cadeia de voz.
- Sai: abas, `topbar.rs` (a marca fica na barra de título), `mixer.rs`, `mixer_layout.rs`, `faderview.rs` e `fader.rs` (os faders verticais), se nada mais os usar.

## 6. Restrições, riscos, suposições
- Risco: reescrita grande da interface. Cada fatia mantém o app funcionando; reverter é `git revert` do commit da fatia.
- Restrição: nenhuma janela na frente do usuário nos testes; o motor real nunca é parado nos testes.
- S1: o nome do executável basta ("EscapeFromTarkov", "Discord"); nome bonito do jogo fica para depois, se ele pedir.

## 7. Microtasks
### T1 · nomes dos apps por canal · N2 [P]
- Serve: CA4, CA6. Arquivos: `crates/ressoa-win/src/sessions.rs`, `crates/ressoa-ui/src/audio.rs`.
- Pronto quando: `active_apps` com testes de `app_name` e `tidy`; `SlotState.apps` preenchido a cada 2 s com a janela aberta.
- [ ] feito
### T2 · painel da cadeia de voz · N3 [P]
- Serve: CA1, CA3. Arquivo: `crates/ressoa-ui/src/screens/voice.rs`.
- Pronto quando: 9 cartões na ordem do motor, presets aplicados por `mic_presets::apply`, testes do mapeamento etapa para campo.
- [ ] feito
### T3 · tela do fluxo, gaveta e barra de estado · N3
- Serve: CA1, CA2, CA5, CA6. Depende de: T1 e T2 (integração no fim). Arquivos: resto do `crates/ressoa-ui`.
- Pronto quando: sem abas; `flow_layout::compute` testado; capturas sem foco batem com o mockup.
- [ ] feito
### CP1 · após T1 a T3 · N0
- Verificar: portões do CA7, build release, capturas, CPU parada, e o `ressoa.exe status` depois de instalar.

## 8. Registro
- 2026-12-14: aprovada no chat pelo Evandro, com o pedido explícito de mostrar o 7.1 virtual e o Super Stereo; eles ficam sempre visíveis no bloco do Fone.
- 2026-12-14: opção 2 (Fluxo de sinal) escolhida na rodada de frentes; o mockup v1 mostrava 7 etapas de voz numa ordem que não é a do motor, então a v2 segue a ordem real das 9 etapas.
