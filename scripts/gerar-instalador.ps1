# Gera o instalador do Ressoa (Ressoa-Instalador-<versão>.exe) a partir do main, para mandar a quem não tem o repositório.
# Uso: powershell -ExecutionPolicy Bypass -File scripts\gerar-instalador.ps1 [-Assinatura Teste|Producao] [-PacoteDriver <pasta>] [-Makensis <caminho do makensis.exe>]
#   -Assinatura Teste (padrão)  gera o driver com scripts\gerar-driver.ps1 (certificado de TESTE) e o leva na carga, com o .cer de teste.
#                               Instalador só para a VM em modo de teste: sai de qualquer branch (com a árvore limpa) e leva "-teste" no nome.
#   -Assinatura Producao        leva o pacote assinado pela Microsoft (atestação) que está em -PacoteDriver (RessoaAudio.sys, .inf e .cat). Só sai do main.
# O makensis vem do parâmetro, da variável MAKENSIS, do PATH ou de %USERPROFILE%\omplice-build\tools\nsis-3.13.
# Gravado em UTF-8 com BOM: sem ele o PowerShell 5.1 lê os acentos das mensagens como ANSI.
param([string]$Makensis, [ValidateSet('Teste', 'Producao')][string]$Assinatura = 'Teste', [string]$PacoteDriver)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
$branch = git -C $repo rev-parse --abbrev-ref HEAD
if ($Assinatura -eq 'Producao') {
    if ($branch -ne 'main') { throw "o instalador de produção só sai do main (branch atual: $branch)" }
    if (-not $PacoteDriver -or -not (Test-Path (Join-Path $PacoteDriver 'RessoaAudio.inf'))) { throw '-PacoteDriver precisa apontar para a pasta do pacote assinado pela Microsoft (RessoaAudio.inf, .sys e .cat)' }
} else {
    Write-Warning "instalador de TESTE (branch $branch): só para a VM em modo de teste, não é para ninguém mais"
}
if (git -C $repo status --porcelain) { throw 'há mudanças sem commit; faça o commit antes de gerar o instalador' }

if (-not $Makensis) { $Makensis = $env:MAKENSIS }
if (-not $Makensis) { $Makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source }
if (-not $Makensis) { $Makensis = Join-Path $env:USERPROFILE 'omplice-build\tools\nsis-3.13\makensis.exe' }
if (-not (Test-Path $Makensis)) { throw "makensis não encontrado ($Makensis); baixe o NSIS 3 em nsis.sourceforge.io" }

$build = Join-Path $env:USERPROFILE 'omplice-build'
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $build 'target-ressoa' }
cargo build --release -p ressoa -p ressoa-ui --manifest-path (Join-Path $repo 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'build falhou' }
$bin = Join-Path $env:CARGO_TARGET_DIR 'release'

# Carga: os dois executáveis, os assets e o pacote do driver, como o "ressoa install" espera encontrar ao lado do ressoa.exe.
$out = Join-Path $build 'ressoa-instalador'
$payload = Join-Path $out 'carga'
if (Test-Path $payload) { Remove-Item $payload -Recurse -Force }
New-Item -ItemType Directory -Force -Path $payload | Out-Null
Copy-Item (Join-Path $bin 'ressoa.exe'), (Join-Path $bin 'ressoa-ui.exe') $payload
Copy-Item (Join-Path $repo 'assets') (Join-Path $payload 'assets') -Recurse

# O pacote do driver vai em driver\, onde o "ressoa driver install" o procura (ao lado do ressoa.exe).
$driverDir = Join-Path $payload 'driver'
New-Item -ItemType Directory -Force -Path $driverDir | Out-Null
if ($Assinatura -eq 'Teste') {
    # Processo à parte: o gerar-driver.ps1 abre o ambiente do Visual Studio, que muda o PATH de quem o chama.
    powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'gerar-driver.ps1')
    if ($LASTEXITCODE -ne 0) { throw 'gerar-driver.ps1 falhou' }
    $saidaDriver = Join-Path $build 'driver-build'
    Copy-Item (Join-Path $saidaDriver 'pacote\*') $driverDir
    Copy-Item (Join-Path $saidaDriver 'cert\RessoaAudioTeste.cer') $driverDir
} else {
    Copy-Item (Join-Path $PacoteDriver '*') $driverDir
}

# O ícone é o mesmo que o build do ressoa-ui embute (gerado em release\build\ressoa-ui\<hash>\out).
$icon = Get-ChildItem (Join-Path $bin 'build\ressoa-ui') -Recurse -Filter 'ressoa.ico' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $icon) { throw 'ícone ressoa.ico não encontrado no build do ressoa-ui' }

$commit = git -C $repo rev-parse --short HEAD
$date = git -C $repo log -1 --format=%cd --date=format:%Y.%m.%d
$count = git -C $repo rev-list --count HEAD
$sufixo = if ($Assinatura -eq 'Teste') { '-teste' } else { '' }
$exe = Join-Path $out "Ressoa-Instalador-$date-$commit$sufixo.exe"
& $Makensis /V2 /INPUTCHARSET UTF8 "/DPAYLOAD=$payload" "/DICON=$($icon.FullName)" "/DVERSION=$date.$count" "/DCOMMIT=$commit" "/DOUTFILE=$exe" (Join-Path $repo 'installer\ressoa.nsi')
if ($LASTEXITCODE -ne 0) { throw 'makensis falhou' }
Remove-Item $payload -Recurse -Force

$mb = [math]::Round((Get-Item $exe).Length / 1MB, 2)
Write-Host "Instalador: $exe ($mb MB)"
if ($mb -gt 20) { Write-Warning 'passou de 20 MB: o Discord sem Nitro não aceita o arquivo' }
