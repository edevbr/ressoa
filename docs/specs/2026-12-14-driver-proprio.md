# Driver de áudio próprio: Ressoa independente do Sonar
**Autor:** Evandro · **Data:** 2026-12-14 · **Porte:** grande · **Status:** em execução (decisão do Evandro: driver próprio, certificado EV no MEI, testes na VM)

## 1. Objetivo
O Ressoa traz o próprio driver de áudio e deixa de depender do SteelSeries Sonar. Para o Ressoa o Sonar não existe: nada de GG, APO, driver ou backup do Sonar na instalação e no uso.

## 2. Escopo
- Dentro:
  - Driver `RessoaAudio` (WDK, C++, WaveRT, derivado do exemplo de áudio da Microsoft), em `driver/` no repositório:
    - quatro alto-falantes virtuais que só recebem o som (o motor lê por loopback, como hoje): "Ressoa Jogo" (7.1), "Ressoa Chat", "Ressoa Mídia", "Ressoa Aux" (estéreo);
    - o microfone virtual "Ressoa Microfone" alimentado por um alto-falante interno do próprio driver (cabo por buffer circular), que o motor usa para entregar o microfone tratado;
    - propriedade de endpoint própria com o papel de cada dispositivo, os mesmos números de hoje (Chat 1, Jogo 2, microfone 3, Mídia 5, Aux 6).
  - Motor e interface reconhecem os dispositivos pela propriedade do Ressoa; sai todo o código ligado ao Sonar em tempo de execução e na instalação (`sonar.rs`, checagem do driver do Sonar, GG, APO).
  - `ressoa driver install` e `ressoa driver uninstall` (com elevação) e o instalador NSIS pedindo administrador para o driver.
  - Assinatura: de teste para a VM; de produção por atestação da Microsoft com o certificado EV.
- Fora: macOS, ARM64 (por enquanto), efeitos dentro do driver (tudo continua no motor).

## 3. Critérios de aceite
- CA1: O kit de driver (WDK) roda sem administrador, a partir de pacotes NuGet em `%USERPROFILE%\omplice-build`, e compila o exemplo da Microsoft sem mudanças. → build.
- CA2: `RessoaAudio` compila sem avisos (nível 4), passa no `InfVerif`, é compatível com a integridade de memória (HVCI) e sai assinado com certificado de teste. → build, `infverif`, `signtool verify`.
- CA3: Na VM em modo de teste: aparecem os quatro alto-falantes e o microfone com os nomes; um tom tocado no alto-falante interno do microfone sai no "Ressoa Microfone"; o motor toca os quatro canais no fone; o teste de compartilhamento de tela continua sem eco (`ressoa-bench share-test`). → roteiro na VM.
- CA4: Numa VM sem o SteelSeries GG, o instalador instala o driver e o Ressoa toca. → roteiro na VM.
- CA5: Driver assinado pela Microsoft (atestação) instala num Windows 11 comum, sem modo de teste. → instalação na VM com o modo de teste desligado.

## 4. Desenho
- Base: `audio/simpleaudiosample` do repositório Windows-driver-samples da Microsoft (licença no aviso de terceiros), com a tabela de endpoints aumentada como no `sysvad`.
- Propriedade de papel: `PKEY_Ressoa_Role` com GUID novo do Ressoa, gravada pelo INF na chave `EP\<n>` de cada endpoint. No motor, `ressoa_win::devices` troca a propriedade lida; o resto (papéis, loopback, cabo do microfone) continua.
- Instalação do driver: dispositivo raiz `Root\RessoaAudio` criado pela SetupAPI (como o `devcon install`), pacote no repositório de drivers pelo `pnputil`.
- Teste: nunca no PC principal antes de passar na VM (modo de teste quebra anti-cheat; erro de driver é tela azul).

## 5. Fases
- F1: kit de driver e exemplo da Microsoft compilando (CA1).
- F2: `RessoaAudio` (CA2).
- F3 (feita, no branch `driver-proprio`): motor sem Sonar e `ressoa driver install/uninstall`.
- F4: testes na VM (CA3, CA4), pelo roteiro `docs/roteiros/vm-driver.md`. Precisa da Plataforma do Hipervisor do Windows ligada (administrador e reinício) e do QEMU.
- F5: certificado EV do MEI (SSL.com, EV para empresário individual, assinatura em nuvem), conta no programa de hardware da Microsoft, testes HLK e envio para certificação WHCP (a atestação serve só de etapa de teste), instalador final (CA5).

## 6. Riscos
- Driver de kernel com erro dá tela azul: só na VM até a F4 passar.
- A Microsoft pode demorar a aprovar a conta do programa de hardware; sem ela não há instalação em PC de terceiros.

## 7. Registro
- 2026-12-15: primeira rodada na VM (F4). Defeitos medidos e corrigidos no driver, um commit cada:
  - Relógio: o período do `ExSetTimer` estava em ms e a API conta em 100 ns (loopback a ~500 kHz, intervalo de 1 ms). Com o período certo o timer periódico do Windows ainda acumulava o atraso de cada disparo (46,4 kHz, 3 % lento, centenas de descontinuidades); o timer virou de um disparo só, rearmado pelo calendário (`m_NextTick`): loopback em 48000 Hz, intervalo p50 de ~9,9 ms e descontinuidades de centenas para 1 a 6.
  - "Ressoa Jogo" 7.1: o endpoint ficava sem formato de dispositivo (`GetMixFormat` e exclusivo davam 0x88890008) porque a interseção padrão do PortCls não conhece a máscara de um formato de 8 canais. O miniport tem a própria `DataRangeIntersection`, que devolve o formato da tabela com a máscara certa: mix de 8 canais, F32, máscara 0x63F, exclusivo também em 8 canais F32.
  - Cabo do microfone: o Windows escolhia mono 44,1 kHz para a captura e estéreo 48 kHz para a saída, e o cabo só entrega som com o mesmo formato (-240 dBFS). Os dois pinos do cabo ficaram com um formato só, 48 kHz, estéreo, PCM 24 bits (float 32 deixa o endpoint "não presente": o Windows não monta o formato do dispositivo), e a checagem de formato do cabo saiu. O relé do motor (`open_mic`) abre a entrada do cabo em exclusivo nesse formato (I24Packed) e, no compartilhado, o Windows converte. `miclink` mede -12,04 dBFS (o tom tocado) no exclusivo e no compartilhado.
  - Nomes: o nome é o do pino do jack (`KSPIN_DESCRIPTOR.Name`, um GUID por endpoint, texto em `HKR\MediaCategories` no INF). O Windows fixa "Alto-falantes" para a categoria `KSNODETYPE_SPEAKER` e ignora o `Name`, então as saídas usam `KSNODETYPE_LINE_CONNECTOR` (o microfone mantém `KSNODETYPE_MICROPHONE`). Nomes: Ressoa Jogo, Chat, Mídia, Aux, entrada do microfone (a saída do cabo) e Microfone. O nome só vale na primeira criação do endpoint (trocar o driver não renomeia; `ressoa driver uninstall` e `install`). Gravar o nome por `EP\0` (`PKEY_Device_DeviceDesc`) não funciona: o endpoint builder escreve depois. Convivência com `names.rs`: o `driver_name` do motor repete os nomes do INF, o motor renomeia Jogo, Chat, Mídia, Aux e o microfone para "Ressoa: <fone>" etc. e devolve os nomes do INF ao parar (medido na VM); a entrada do cabo não é renomeada.
  - Mídia e Aux "Unknown" no probe: é a regra do motor (`sync_virtual_endpoints`): os dois canais vêm desligados na configuração padrão (`Config::default`) e o motor oculta o endpoint de cada canal desligado; ao ligar o canal o endpoint volta. Não é defeito.
  - Prova na VM (instalação do zero): `status` com `Estado: rodando` e sem mensagem, `engine.log` sem `0x8889`, probe com os seis nomes, `share-test` com as três linhas `[ok]` (CA15 passou), tom do Jogo e do Chat no dispositivo físico a -12 dBFS (o tom tocado). O microfone físico emulado da VM não tem sinal: o nível do "Ressoa Microfone" no `share-test` é -240 dBFS e só prova que o relé abriu.
- 2026-12-15: Política de drivers do Windows (atualização de abril de 2026; https://support.microsoft.com/en-us/windows/hardware/drivers/the-windows-driver-policy e o anúncio de 26/03/2026): em modo de imposição só carregam drivers certificados pelo WHCP ou na lista de permissão; a Microsoft não diz se a assinatura por atestação vale (pergunta aberta nos comentários do anúncio). O driver do Sonar instalado no PC do Evandro tem a EKU 1.3.6.1.4.1.311.10.3.5 (Windows Hardware Driver Verification, certificação WHCP), não a de atestação. Decisão: a F5 mira a certificação WHCP (EV, conta no Hardware Dev Center, testes HLK com controlador em VM Windows Server de avaliação e a VM de testes como cliente); atestação só como etapa de teste.
- 2026-12-15: Driver em C++ (PortCls agora; ACX fica para avaliar depois). O teste de ferramentas estáticas do WHCP exige CodeQL para C/C++ e não há caminho documentado para Rust (estudo em `C:\Users\Evandro\omplice-build\rust-driver\viabilidade.md`: um driver KMDF em Rust e os bindings do ACX compilam, mas o projeto da Microsoft ainda não é recomendado para produção). O motor continua em Rust.
- 2026-12-14: F1 e F2 prontas. Kit WDK/SDK 10.0.26100.6584 por NuGet (o 28000 pede VS 2026) e toolset de driver do VSIX oficial com SHA-256 fixado, tudo em `%USERPROFILE%\omplice-build`, sem administrador. `RessoaAudio` em WDM puro: seis endpoints, papel em `{8BB51D52-CDC3-49F2-B5C0-F005DB629F79},1` (VT_UI4) no `EP\0` de cada endpoint, cabo do microfone com 20 ms de pré-enchimento e sem conversão de formato (formatos diferentes nos dois lados dão silêncio). Build sem avisos, HVCI ok, InfVerif ok, assinado com certificado de teste em memória. Guarda contra BlockAlign zero no cabo acrescentada na revisão.
- 2026-12-14: F3 não entra no `main` instalado antes do driver assinado pela Microsoft: no PC do Evandro não dá para usar modo de teste (anti-cheat), então trocar o motor para o driver próprio antes disso o deixaria sem som. A F3 fica em branch até a F5.
- 2026-12-14: o instalador anterior exigia o driver do Sonar; o Evandro corrigiu o conceito: o Ressoa é alternativa ao Sonar, não complemento.
- 2026-12-14: F3 feita no branch `driver-proprio` (nada entra no `main` antes da F5):
  - Motor e interface reconhecem os dispositivos pela propriedade `{8BB51D52-CDC3-49F2-B5C0-F005DB629F79},1` do endpoint; se o repositório de propriedades do endpoint não a trouxer, o papel vem de `EP\0` na chave da interface de topologia do adaptador (só para endpoints cujo nome termina em "(Ressoa Audio)"). Saiu tudo do Sonar: `sonar.rs`, a checagem do processo e do APO, os códigos de saída 3, 5 e 6 do motor, o GG e o backup. `vad_role` virou `role`; o campo `role` do `config.toml` já tinha esse nome, então nenhuma configuração antiga deixa de carregar.
  - `ressoa driver install` e `ressoa driver uninstall` (`crates/ressoa/src/driver.rs`): sem elevação, o comando se relança com o verbo `runas` e espera; elevado, publica o pacote com `pnputil /add-driver /install`, cria `Root\RessoaAudio` pela SetupAPI (`UpdateDriverForPlugAndPlayDevicesW`) e não repete o que já existe. A remoção apaga os dispositivos com esse id e todos os `oemNN.inf` do `RessoaAudio.inf`; sem nada instalado, nem pede administrador.
  - `ressoa install` instala o driver quando faltam os dispositivos (um pedido de administrador) e copia `driver\` junto; `ressoa uninstall` remove o driver. O instalador NSIS continua sem administrador, leva `driver\` na carga e `scripts\gerar-instalador.ps1` ganhou `-Assinatura Teste|Producao`.
  - Sem os dispositivos do Ressoa o motor fica degradado com "driver do Ressoa não encontrado" (log e marca `DRIVER_MISSING` no status), e a interface mostra a mensagem com o botão "Instalar o driver do Ressoa".
  - Fica para a VM (F4): o Windows repassar a propriedade para o endpoint (senão vale o `EP\0`, que também precisa ser conferido: o endpoint tem de levar ao filtro de topologia certo); a criação do dispositivo do zero e a repetição do `driver install`; a remoção completa; o pedido de administrador (UAC) vindo do instalador NSIS, do `ressoa install` e do botão da interface; os quatro canais e o microfone tocando pelo motor, com o cabo no mesmo formato nos dois lados; `ressoa-bench share-test`.
