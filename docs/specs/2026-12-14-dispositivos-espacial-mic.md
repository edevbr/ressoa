# Fone em uso, nomes "Ressoa: <fone>", 7.1 virtual e Super Stereo, presets de microfone
**Autor:** Evandro · **Data:** 2026-12-14 · **Porte:** grande · **Status:** em execução

## 1. Objetivo
Os apps nunca ficam sem som por causa do modo exclusivo; o Windows mostra os canais do Ressoa com o nome do fone; qualquer fone ganha 7.1 virtual e Super Stereo; o microfone ganha a cadeia de voz do Blue VO!CE com 30 presets.

## 2. Escopo
- Dentro: motor (`crates/ressoa`, `crates/ressoa-win`), DSP (`crates/ressoa-dsp`), configuração (`crates/ressoa-config`), linha de comando, dados (HRTF, presets), bench.
- Fora: telas do `ressoa-ui` (outra sessão está refazendo a interface; os controles visuais entram depois, por mockup aprovado). Nome "DTS" (marca e processamento da DTS, licenciados; o nosso é próprio).

## 3. Critérios de aceite
- CA1: Com a saída em modo exclusivo, se o padrão do Windows (qualquer papel) passar a ser o fone físico que o Ressoa segura, o Ressoa devolve o padrão ao endpoint virtual em até 1 s (Console e Multimídia para Jogo, Comunicações para Chat) e registra no `engine.log` a causa. O mesmo vale para o microfone físico (padrão de captura volta para o Microphone virtual). → teste da regra de decisão + prova manual: trocar a saída do Windows para o PRO X 2, abrir um vídeo e ouvir; log com a linha da devolução.
- CA2: Os endpoints virtuais aparecem no Windows como `Ressoa: <fone>` (Jogo), `Ressoa Chat: <fone>`, `Ressoa Mídia: <fone>`, `Ressoa Aux: <fone>` e o microfone como `Ressoa: <microfone>`; o nome acompanha a troca de fone; `restore-defaults` e `uninstall` devolvem os nomes originais guardados. → teste dos nomes + leitura do `PKEY_Device_DeviceDesc` depois de instalar e depois de desfazer.
- CA3: `output.spatial.surround = true` faz o canal Jogo (7.1) sair binaural com HRTF (MIT KEMAR, 8 alto-falantes virtuais em BS.775, LFE somado com filtro), com sala curta para externalizar; desligado não custa nada. → teste de energia por canal e de simetria L/R + bench de CPU.
- CA4: `output.spatial.super_stereo = true` faz o som estéreo (Chat, Mídia, Aux e o Jogo quando vier estéreo) sair em alto-falantes virtuais a ±30° com a mesma sala. → teste + bench.
- CA5: O microfone tem a cadeia de voz (passa-alta, redução de ruído, noise gate, compressor, de-esser, de-popper, EQ de 3 bandas, limitador, ganho de entrada) com os parâmetros do G HUB, e `ressoa mic-preset <nome>` aplica um dos 30 presets; `ressoa mic-preset` lista. → testes de cada etapa + teste de carga dos 30 presets + bench.
- CA6: Orçamento: motor com tudo desligado igual a hoje; com 7.1 virtual ou cadeia de voz ligados, custo medido no `ressoa-bench` e anotado; latência adicional ≤ 3 ms. → `ressoa-bench`.
- CA7: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `cargo run -p cyclomatic -- --max 10 crates` passam.

## 4. Contexto verificado
- `crates/ressoa-win/src/stream.rs:19` define `AUDCLNT_E_DEVICE_IN_USE` sem uso. Prova: `Initialize` compartilhado no PRO X 2 com o Ressoa rodando devolve `0x8889000A`; no Sonar Gaming e no monitor, `S_OK` (14/12).
- `crates/ressoa/src/engine.rs:~310-318` troca de dispositivo por polling de 5 s; sem `IMMNotificationClient`.
- `crates/ressoa-win/src/policy.rs:10-41` vtable do `IPolicyConfig`, `set_property_value` (12) declarado e sem uso. Prova: `SetPropertyValue(PKEY_Device_DeviceDesc)` sem administrador devolve `S_OK` (14/12).
- `crates/ressoa/src/defaults.rs` `restore`, `state.toml`; `crates/ressoa/src/rt.rs:~390-500` `Mic` (ganho e limitador); `crates/ressoa-dsp/src/mix.rs:9-20` downmix BS.775.
- Presets: `assets/mic-presets/ghub-locais.json` (13, extraídos do G HUB instalado); os outros 17 em `assets/mic-presets/ghub-comunidade.json` (pesquisa, com fonte e marca de confirmado).
- HRTF: MIT KEMAR (Gardner e Martin, 1994), uso livre inclusive comercial citando os autores.

## 5. Desenho
- CA1: `IMMNotificationClient` registrado pelo motor; `OnDefaultDeviceChanged` só agenda (sem trabalho no callback), a thread do motor decide com uma função pura `redirect_for(flow, role, new_default, held_ids) -> Option<target>`. Polling de 5 s continua como rede de segurança.
- CA2: nomes por função pura `virtual_names(fone, mic) -> [(endpoint, nome)]`; originais guardados no `state.toml` antes da primeira troca.
- CA3/CA4: convolução particionada por FFT (`realfft`, MIT/Apache) com HRIR KEMAR reamostrada para a taxa do motor e embutida; etapa estéreo depois do downmix atual, desligada = sem custo.
- CA5: cadeia de voz em `ressoa-dsp/src/voice/`; `Input` ganha `voice: VoiceSettings` (mesmos nomes e unidades do G HUB) e `voice_preset: Option<String>`.

## 6. Riscos
- Trocar o padrão do Windows contra a vontade da pessoa: só quando a saída é exclusiva e o padrão é exatamente o fone segurado (com exclusivo desligado não há conflito e nada é trocado).
- Presets da comunidade sem valores públicos: entram só os confirmados; o que faltar para 30 fica dito no relatório.

## 7. Microtasks
- R1 · CA1, CA2 · `ressoa-win` (policy, notificação), `ressoa` (engine, defaults, cli) · N3
- R2 · CA3, CA4, CA6 · `ressoa-dsp` (spatial), `rt.rs` (Lane), `model.rs` (Output.spatial), bench, `docs/creditos-imagens.md` · N3
- R3 · CA5, CA6 · `ressoa-dsp` (voice), `rt.rs` (Mic), `model.rs` (Input.voice), presets, cli · N3
- CP · CA7 + prova manual de CA1 e CA2 no PC do Evandro · N0

## 8. Registro
2026-12-14 — trabalho em worktree `C:/Users/Evandro/dev/ressoa-dispositivos` (branch `feat/dispositivos-espacial-mic`) porque outra sessão edita `ressoa-ui` no repositório principal.
