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
- F3: motor sem Sonar e `ressoa driver install/uninstall`.
- F4: testes na VM (CA3, CA4). Precisa da Plataforma do Hipervisor do Windows ligada (administrador e reinício) e do QEMU.
- F5: certificado EV do MEI (SSL.com, EV para empresário individual, assinatura em nuvem), conta no programa de hardware da Microsoft, envio por atestação, instalador final (CA5).

## 6. Riscos
- Driver de kernel com erro dá tela azul: só na VM até a F4 passar.
- A Microsoft pode demorar a aprovar a conta do programa de hardware; sem ela não há instalação em PC de terceiros.

## 7. Registro
- 2026-12-14: F1 e F2 prontas. Kit WDK/SDK 10.0.26100.6584 por NuGet (o 28000 pede VS 2026) e toolset de driver do VSIX oficial com SHA-256 fixado, tudo em `%USERPROFILE%\omplice-build`, sem administrador. `RessoaAudio` em WDM puro: seis endpoints, papel em `{8BB51D52-CDC3-49F2-B5C0-F005DB629F79},1` (VT_UI4) no `EP\0` de cada endpoint, cabo do microfone com 20 ms de pré-enchimento e sem conversão de formato (formatos diferentes nos dois lados dão silêncio). Build sem avisos, HVCI ok, InfVerif ok, assinado com certificado de teste em memória. Guarda contra BlockAlign zero no cabo acrescentada na revisão.
- 2026-12-14: F3 não entra no `main` instalado antes do driver assinado pela Microsoft: no PC do Evandro não dá para usar modo de teste (anti-cheat), então trocar o motor para o driver próprio antes disso o deixaria sem som. A F3 fica em branch até a F5.
- 2026-12-14: o instalador anterior exigia o driver do Sonar; o Evandro corrigiu o conceito: o Ressoa é alternativa ao Sonar, não complemento.
