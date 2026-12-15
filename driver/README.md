# RessoaAudio: driver de áudio virtual do Ressoa

Driver WaveRT (WDM sobre o PortCls) com os dispositivos que o Ressoa usa no lugar do SteelSeries Sonar.
Spec: `docs/specs/2026-12-14-driver-proprio.md`. Nome do dispositivo: "Ressoa Audio"; id de hardware: `Root\RessoaAudio`.

**Nunca instale nem carregue este driver no PC principal.** Erro de driver é tela azul e o modo de teste quebra anti-cheat. Só na VM.

## Endpoints

| Endpoint (nome no Windows)                    | Tipo   | Canais       | Papel | O que faz                                          |
|-----------------------------------------------|--------|--------------|-------|----------------------------------------------------|
| Ressoa Jogo                                   | saída  | 7.1 (8)      | 2     | descarta o som (o motor lê pelo loopback)          |
| Ressoa Chat                                   | saída  | estéreo      | 1     | descarta o som                                     |
| Ressoa Mídia                                  | saída  | estéreo      | 5     | descarta o som                                     |
| Ressoa Aux                                    | saída  | estéreo      | 6     | descarta o som                                     |
| Ressoa Microfone (entrada do motor)           | saída  | estéreo/mono | 3     | o que toca aqui sai em "Ressoa Microfone" (cabo)   |
| Ressoa Microfone                              | captura| estéreo/mono | 3     | entrega o que está no cabo; silêncio se não houver |

Formatos de todos: float 32 e PCM 24/16 bits, a 48 kHz (padrão: float 32, 48 kHz) e 44,1 kHz. Modos de sinal: padrão e RAW.
Modo exclusivo permitido. Sem nós de volume/mudo na topologia: o volume é o do próprio Windows.

### O cabo

A saída "entrada do motor" e a captura "Ressoa Microfone" se ligam por um buffer circular do driver (`src/cable.cpp`):
spinlock, buffer estático de 128 KiB (nada é alocado no caminho do áudio), excesso descartado, silêncio quando não há som.
Sem conversão no kernel: **os dois lados precisam estar no mesmo formato** (taxa, canais, bits e float/PCM); se
forem diferentes, a captura recebe silêncio. Sem a captura aberta, o que toca na saída é descartado. A captura só começa
a ler depois de 20 ms de pré-enchimento (absorve a fase entre os dois relógios), então o cabo soma de 10 a 20 ms de atraso.

## Propriedade de papel (lida pelo motor)

Propriedade de endpoint própria do Ressoa, gravada pelo INF em `EP\0` da interface de topologia de cada endpoint:

| Campo        | Valor                                          |
|--------------|------------------------------------------------|
| `fmtid`      | `{8BB51D52-CDC3-49F2-B5C0-F005DB629F79}`       |
| `pid`        | `1`                                            |
| tipo         | `VT_UI4` (valor do papel: 1 Chat, 2 Jogo, 3 Microfone, 5 Mídia, 6 Aux) |

Em C: `DEFINE_PROPERTYKEY(PKEY_Ressoa_Role, 0x8bb51d52, 0xcdc3, 0x49f2, 0xb5, 0xc0, 0xf0, 0x05, 0xdb, 0x62, 0x9f, 0x79, 1);`.
Leitura no motor (`ressoa-win`, `devices.rs` e `role.rs`): `IMMDevice::OpenPropertyStore(STGM_READ)` e `GetValue(PKEY_Ressoa_Role)`.
Se o repositório do endpoint não trouxer a propriedade (só a VM prova se o Windows a repassa) e o nome do endpoint terminar
em "(Ressoa Audio)", o motor chega ao filtro de topologia do adaptador (`IDeviceTopology`, conector 0, `IPart::GetTopologyObject`),
abre a chave da interface (`SetupDiOpenDeviceInterfaceRegKey`) e lê `EP\0` (valor `{8BB51D52-...},1`, REG_DWORD).

## Compilar e assinar (de teste)

```
powershell -ExecutionPolicy Bypass -File scripts\gerar-driver.ps1            # restaura o kit, compila, InfVerif, catálogo, assina
powershell -ExecutionPolicy Bypass -File scripts\gerar-driver.ps1 -Analise   # idem, com a análise de código do WDK (DriverRecommendedRules)
powershell -ExecutionPolicy Bypass -File scripts\gerar-driver.ps1 -Amostra   # compila o SimpleAudioSample da Microsoft sem mudança (prova do kit)
```

Sem administrador. Tudo pesado fica em `%USERPROFILE%\omplice-build` (E: está quase cheio): `wdk\` (pacotes NuGet), `tools\nuget.exe`,
`driver-build\` (`obj\`, `vctargets\`, `pacote\` com o `.sys`/`.inf`/`.cat` assinados, `cert\` com o certificado de teste).

- **Kit:** `packages.config` fixa WDK, SDK e SDK x64 em `10.0.26100.6584`, a versão que a Microsoft indica para o Visual Studio 2022
  (o WDK 28000 exige o Visual Studio 2026). O NuGet não traz a cola do MSBuild para o toolset `WindowsKernelModeDriver10.0`
  (é o componente "Windows Driver Kit" do VS, que exigiria o instalador). O script baixa esse VSIX de 55 KB do CDN da Microsoft
  (SHA-256 fixado no script) e o sobrepõe a uma **cópia** de `MSBuild\Microsoft\VC\v170`. Nada do Visual Studio é alterado.
  Se o Visual Studio for atualizado, apague `driver-build\vctargets` para o script refazer a cópia.
- **Compilação:** Release x64, aviso nível 4 como erro (compilador e linker), sem Spectre (as bibliotecas Spectre exigem o instalador).
- **HVCI:** `/INTEGRITYCHECK`, NX, alinhamento de página, pool só por `ExAllocatePool2` (NX). O script lê o cabeçalho PE e falha se faltar
  integridade de código ou houver seção gravável e executável.
- **Assinatura de teste:** certificado autoassinado (`CN=Ressoa Audio (teste)`) criado na memória e guardado só em `driver-build\cert\`
  (senha do `.pfx` no script). A assinatura usa `Set-AuthenticodeSignature` com a chave só na memória: o `signtool sign /f` deixa a chave
  privada em `%APPDATA%\Microsoft\Crypto\Keys`. O certificado nunca entra no repositório de certificados do PC. `signtool verify /pa` acusa
  raiz não confiável (esperado). Na VM: instalar o `RessoaAudioTeste.cer` (Root e TrustedPublisher) e `bcdedit /set testsigning on`.

## Estrutura

| Arquivo                         | Função                                                                             |
|---------------------------------|------------------------------------------------------------------------------------|
| `src/adapter.cpp`               | `DriverEntry`, `AddDevice`, `StartDevice`: registra wave + topologia de cada endpoint |
| `src/endpoints.cpp`             | tabela de endpoints, formatos, pinos e filtros                                     |
| `src/wave.cpp`, `wave.h`        | miniport WaveRT: formatos, modos, criação do stream                                |
| `src/stream.cpp`, `stream.h`    | stream: relógio por QPC, timer de notificação, descarte / cabo                     |
| `src/cable.cpp`, `cable.h`      | buffer circular do cabo                                                            |
| `src/topology.cpp`              | miniport de topologia e descrição de jack                                          |
| `src/props.cpp`, `newdelete.cpp`| resposta a BASICSUPPORT; new/delete sobre o pool NX                                |
| `RessoaAudio.inx`               | INF (UTF-16 na pasta de trabalho, UTF-8 no git: ver `.gitattributes`)              |

Ficou de fora do exemplo da Microsoft: KMDF, microfone-array, gerador de tom, gravação de áudio em arquivo, DRM, modo de pacote
(`IMiniportWaveRTInputStream`/`OutputStream`), os restos de loopback e offload do filtro wave, estado de mixer virtual,
nós de volume/mudo/medidor, gerenciamento de energia próprio (`IAdapterPowerManagement`, idle) e o ETW do exemplo.
O `simpleaudiosample` não tem USB, Bluetooth nem keyword spotting (isso é do `sysvad`); do `sysvad` só veio o padrão de tabela de endpoints.
