# Roteiro: driver do Ressoa na VM (F4, CA3 e CA4)

Só na VM. Nunca no PC principal: erro de driver é tela azul e o modo de teste quebra anti-cheat.

Ponto de partida: Windows 11 x64 limpo, sem o SteelSeries GG, com um snapshot antes de começar, e Secure Boot desligado.
No PC de desenvolvimento, gere os arquivos (não instalam nada):

```
powershell -ExecutionPolicy Bypass -File scripts\gerar-instalador.ps1          # Ressoa-Instalador-<data>-<commit>-teste.exe, com o driver de teste
cargo build --release -p ressoa-bench                                           # ressoa-bench.exe, para as medições
```

Copie para a VM: o instalador, `ressoa-bench.exe` e `%USERPROFILE%\omplice-build\driver-build\cert\RessoaAudioTeste.cer`.

## 1. Preparar a VM (PowerShell como administrador, uma vez)
```
certutil -addstore Root RessoaAudioTeste.cer
certutil -addstore TrustedPublisher RessoaAudioTeste.cer
bcdedit /set testsigning on
shutdown /r /t 0
```
Depois do reinício a marca "Modo de teste" aparece no canto da tela. Tire um snapshot.

## 2. Instalar (CA4)
1. Dois cliques no instalador (sem administrador). O Windows pede a permissão de administrador uma vez, para o driver.
2. Ao terminar, abra um PowerShell comum e confira:
```
pnputil /enum-drivers | findstr /i "ressoaaudio oem"
Get-PnpDevice -Class MEDIA | Where-Object { $_.HardwareID -contains 'Root\RessoaAudio' } | Format-List Status, InstanceId
Get-PnpDevice -Class AudioEndpoint | Where-Object FriendlyName -like '*Ressoa*' | Format-Table Status, FriendlyName
```
Esperado: um pacote publicado, o dispositivo com `Status OK` e seis endpoints com nome próprio: "Ressoa Jogo", "Ressoa Chat", "Ressoa Mídia", "Ressoa Aux", "Ressoa entrada do microfone" e "Ressoa Microfone" (cada um seguido de "(Ressoa Audio)"). Cada um com a forma e o ícone da sua categoria (Configurações, Sistema, Som): Jogo, Mídia e Aux como fone (forma 3, ícone `-3011`), Chat como headset (forma 5, `-3015`), entrada do microfone como entrada de linha (forma 2, `-3012`) e Microfone como microfone (forma 4, `-3014`); ficam em `MMDevices\Audio\<Render|Capture>\<guid>\Properties`, forma em `{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},0` e ícone em `{259abffc-50a7-47ce-af08-68c9a7d73366},12`. Com o motor rodando, Mídia e Aux aparecem como `Unknown`: o motor oculta esses dois canais enquanto estão desligados na configuração (o padrão); Jogo, Chat e o microfone ganham os nomes "Ressoa: <fone>" etc. e voltam aos nomes acima quando o motor para. O nome do INF só vale na primeira criação do endpoint: ao trocar o driver numa VM que já o tinha, rode `ressoa.exe driver uninstall` e `install` para ver os nomes novos.
3. O papel de cada endpoint (propriedade do Ressoa). Se a coluna Papel vier vazia, o Windows não repassou a propriedade e o motor depende do `EP\0`:
```
foreach ($fluxo in 'Render','Capture') {
  Get-ChildItem "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\$fluxo" | ForEach-Object {
    $p = Get-ItemProperty "$($_.PSPath)\Properties"
    [pscustomobject]@{ Fluxo = $fluxo; Papel = $p.'{8bb51d52-cdc3-49f2-b5c0-f005db629f79},1'; Nome = $p.'{a45c254e-df1c-4efd-8020-67d146a850e0},2' }
  }
}
reg query "HKLM\SYSTEM\CurrentControlSet\Control\DeviceClasses" /s /f 8BB51D52
```
Esperado: papéis 2, 1, 5, 6, 3 (render) e 3 (captura). O `reg query` mostra o `EP\0` das interfaces de topologia.
4. O motor reconhece o driver (ele sobe sozinho depois do instalador):
```
& "$env:LOCALAPPDATA\Programs\Ressoa\ressoa.exe" status
.\ressoa-bench.exe probe
Get-Content "$env:LOCALAPPDATA\Ressoa\engine.log" -Tail 20
```
Esperado: `Estado: rodando` sem mensagem, cada endpoint do Ressoa com `role=...` na sondagem, o Jogo com `mix: 48000 Hz, 8 ch, F32, mask=0x63f`, os seis com `min 2.00 ms` e `shared engine period min 128` (a restrição de pacote mínimo do INF, `PacketSize_Constraints2`), o loopback dos canais virtuais com taxa perto de 48000 Hz e intervalo (p50) perto de 10 ms, e nenhuma linha "driver do Ressoa não encontrado" nem `0x8889` no log.
5. Idempotência: `ressoa.exe driver install` de novo (um pedido de administrador, termina sem erro e sem segundo dispositivo: o `Get-PnpDevice` acima continua com um só).

## 3. Som (CA3)
1. Toque algo no "Ressoa Jogo" e no "Ressoa Chat" (Configurações, Sistema, Som, ou `ressoa-bench tone <id> 5 1000` com o id do `probe`). Deve sair no fone ou no dispositivo de saída da VM, tratado pelo motor. Para medir, ponha o motor em modo compartilhado (`ressoa.exe set output.exclusive false`), toque o tom e grave o loopback do físico com `ressoa-bench rec "Alto-falantes" 5 arquivo.wav` (medido na VM: -12 dBFS com o tom de -12 dBFS, -240 dBFS sem tom); depois volte com `ressoa.exe set output.exclusive true`. Taxa do relógio do driver: `ressoa-bench rec "Ressoa Chat" 10 arquivo.wav` deve gravar 480000 amostras.
2. Cabo do microfone: `ressoa-bench miclink` com o motor **parado** (`ressoa.exe stop`) deve passar, com o nível do tom no "Ressoa Microfone" (perto de -12 dBFS) no exclusivo e no compartilhado, e o formato do cabo é um só (48 kHz, estéreo, PCM 24 bits). Com o motor rodando, o relé do microfone abre a entrada do cabo em exclusivo e briga com o tom do teste (`mic: 0x8889000A` no log). A VM não tem sinal no microfone físico emulado: o nível do "Ressoa Microfone" no `share-test` é -240 dBFS e só prova que o relé abriu (`mic de passagem ativo: true`).
3. `ressoa-bench share-test` deve mostrar as três linhas `[ok]`.

### Medições de desempenho (VM, só valem entre configurações da mesma VM)
O fone da VM é emulado e soma uns 50 ms de pipeline, e o CPU do hipervisor não é o de um PC: comparar sempre uma configuração com a outra na mesma VM, nunca com o PC real (Ressoa sobre o driver do Sonar: 32 a 40 ms e cerca de 2% de CPU; Sonar puro: 45,6 ms no Jogo e 104,6 ms no Chat, p99, e cerca de 30%). Tudo com a saída em modo compartilhado (`ressoa.exe set output.exclusive false`): só assim o loopback do dispositivo físico existe; a medição de CPU é com a saída exclusiva, como no uso.
```
.\ressoa-bench.exe latency "Ressoa Jogo" "Alto-falantes" 60        # atraso de cliques entre o canal virtual e o fone (p50 e p99)
.\ressoa-bench.exe continuity "Ressoa Jogo" "Alto-falantes" 180    # 3 min de senoide: falhas por minuto e pacotes de descontinuidade do Windows
.\scripts\medir-recursos.ps1 -Segundos 60 -Processos ressoa,audiodg   # % de um núcleo (ciclos de CPU) do motor e do engine do Windows, com tom no Jogo e no Chat
```
Medido na VM com o driver da segunda rodada (engine em 10 ms): Jogo p50 50,7 ms (p99 50,8), Chat p50 53,0 ms (p99 53,1); 3 min do Jogo até o fone emulado com 0 falhas; CPU em silêncio audiodg 0,79% e ressoa 0,66%; com tom no Jogo e no Chat audiodg 1,51% mais ressoa 0,97%, 2,48% de um núcleo.

Baixa latência (opção, não padrão): o INF diz ao Windows que o pacote mínimo do driver é 128 quadros (2,67 ms), então um app pode pedir esse período ao engine compartilhado (`IAudioClient3`); `ressoa-bench hold 128 <s> <endpoint>...` faz isso e segura os streams (inicie o `hold` ANTES do motor: o primeiro cliente do endpoint fixa o período). Medido na VM com o engine em 128 quadros: Jogo p50 63,6 ms e Chat p50 61,9 ms (pior que os 50,7 e 53,0 de 10 ms) e CPU audiodg 4,72% mais ressoa 0,96% = 5,68% (mais que o dobro do engine em 10 ms: 2,48%). Por isso o motor continua pedindo o período padrão: ganho de latência não apareceu e o custo em CPU é mais que o dobro. Voltar a medir num PC real antes de ligar a opção.

Cabo do microfone (motor parado, `ressoa.exe stop`; destino é o "Ressoa Microfone"):
```
.\ressoa-bench.exe continuity "Ressoa entrada do microfone" "Ressoa Microfone" 180
.\ressoa-bench.exe latency "Ressoa entrada do microfone" "Ressoa Microfone" 30    # use o p50: o p99 pareia um clique perdido com o seguinte
```
A medição de falhas do cabo no padrão (10 ms dos dois lados) tem ruído da VM e da ferramenta: em janelas de 60 s a origem, que é só o loopback da saída antes de entrar no cabo, mostra as mesmas falhas e os mesmos pacotes de descontinuidade que o destino; em 180 s o esperado é 0 falhas, ou 1 leve na partida do sinal. Com 128 quadros em algum lado as falhas são de dezenas a centenas por minuto e vêm do motor de áudio do Windows escrevendo tarde (`staleReads`), não do cabo. Para separar o que é do driver, o build de diagnóstico (`scripts\gerar-driver.ps1 -Diagnostico`, só para a VM, instalado como o normal) grava em `HKLM\SYSTEM\CurrentControlSet\Services\RessoaAudio\Diag` (volátil), ao fechar cada stream, os disparos do timer atrasados (`late>0.5/1/2ms`), perdidos (`lostTicks`) e adiantados (`early`), as leituras do buffer de render que o engine do Windows não escreveu a tempo (`staleReads`) e os contadores do cabo (`primes`, `underruns`, `drops`, `minFillFrames`). Leia com `Get-ItemProperty HKLM:\SYSTEM\CurrentControlSet\Services\RessoaAudio\Diag`, depois de fechar os dois lados do cabo. A chave é volátil mas sobrevive à reinstalação do driver até reiniciar a VM: apague-a (`Remove-Item HKLM:\SYSTEM\CurrentControlSet\Services\RessoaAudio\Diag`, como administrador) antes de medir com outro driver, senão aparecem números de uma rodada antiga.

## 4. Sem o driver, com o botão (item 5 da F3)
```
& "$env:LOCALAPPDATA\Programs\Ressoa\ressoa.exe" driver uninstall      # pede administrador uma vez
& "$env:LOCALAPPDATA\Programs\Ressoa\ressoa.exe" driver uninstall      # repetir: "não está instalado", sem pedido
& "$env:LOCALAPPDATA\Programs\Ressoa\ressoa.exe" status                # Estado: degradado; Mensagem: driver do Ressoa não encontrado
```
Abra o `ressoa-ui.exe`: a barra mostra "Motor com problema", a mensagem e o botão "Instalar o driver do Ressoa". Clique. O Windows pede a permissão e, em segundos, o motor volta para "Motor ligado" sozinho.

## 5. Desinstalar
Configurações, Aplicativos, Aplicativos instalados, Ressoa, Desinstalar (ou `ressoa uninstall`). Esperado: um pedido de administrador, os padrões de áudio de volta nos dispositivos da VM e:
```
pnputil /enum-drivers | findstr /i ressoaaudio        # vazio
Get-PnpDevice | Where-Object FriendlyName -like '*Ressoa*'   # vazio
Test-Path "$env:LOCALAPPDATA\Programs\Ressoa"          # False
```

## 6. Depois (F5, CA5)
Repita os passos 2 a 5 numa VM sem modo de teste e sem o `.cer`, com o instalador de produção (`-Assinatura Producao -PacoteDriver <pasta do pacote assinado pela Microsoft>`).
