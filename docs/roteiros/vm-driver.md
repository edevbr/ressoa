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
Esperado: um pacote publicado, o dispositivo com `Status OK` e seis endpoints (Jogo, Chat, Mídia, Aux, entrada do motor e Microfone).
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
Esperado: `Estado: rodando`, cada endpoint do Ressoa com `role=...` na sondagem e nenhuma linha "driver do Ressoa não encontrado" no log.
5. Idempotência: `ressoa.exe driver install` de novo (um pedido de administrador, termina sem erro e sem segundo dispositivo: o `Get-PnpDevice` acima continua com um só).

## 3. Som (CA3)
1. Toque algo no "Ressoa Jogo" e no "Ressoa Chat" (Configurações, Sistema, Som, ou `ressoa-bench tone <id> 5 1000` com o id do `probe`). Deve sair no fone ou no dispositivo de saída da VM, tratado pelo motor.
2. Cabo do microfone: `ressoa-bench miclink` deve passar (o tom entra na saída "entrada do motor" e sai no "Ressoa Microfone"). Se der silêncio, confira o formato dos dois lados (taxa, canais, bits).
3. `ressoa-bench share-test` deve mostrar as três linhas `[ok]`.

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
