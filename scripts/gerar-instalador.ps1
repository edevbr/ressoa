# Gera o instalador do Ressoa (Ressoa-Instalador-<versão>.exe) a partir do main, para mandar a quem não tem o repositório.
# Uso: powershell -ExecutionPolicy Bypass -File scripts\gerar-instalador.ps1 [-Makensis <caminho do makensis.exe>]
# O makensis vem do parâmetro, da variável MAKENSIS, do PATH ou de %USERPROFILE%\omplice-build\tools\nsis-3.13.
# Gravado em UTF-8 com BOM: sem ele o PowerShell 5.1 lê os acentos das mensagens como ANSI.
param([string]$Makensis)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
$branch = git -C $repo rev-parse --abbrev-ref HEAD
if ($branch -ne 'main') { throw "o instalador só sai do main (branch atual: $branch)" }
if (git -C $repo status --porcelain) { throw 'há mudanças sem commit; faça o commit no main antes de gerar o instalador' }

if (-not $Makensis) { $Makensis = $env:MAKENSIS }
if (-not $Makensis) { $Makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source }
if (-not $Makensis) { $Makensis = Join-Path $env:USERPROFILE 'omplice-build\tools\nsis-3.13\makensis.exe' }
if (-not (Test-Path $Makensis)) { throw "makensis não encontrado ($Makensis); baixe o NSIS 3 em nsis.sourceforge.io" }

# A mesma versão (aaaa.mm.dd.<número de commits>) vai para o instalador e para o VERSIONINFO dos executáveis (build.rs).
$commit = git -C $repo rev-parse --short HEAD
$date = git -C $repo log -1 --format=%cd --date=format:%Y.%m.%d
$count = git -C $repo rev-list --count HEAD
$version = "$date.$count"
$env:RESSOA_VERSION = $version

$build = Join-Path $env:USERPROFILE 'omplice-build'
$env:CARGO_TARGET_DIR = Join-Path $build 'target-ressoa'
cargo build --release -p ressoa -p ressoa-ui --manifest-path (Join-Path $repo 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'build falhou' }
$bin = Join-Path $env:CARGO_TARGET_DIR 'release'

# Carga: os dois executáveis e os assets, como o "ressoa install" espera encontrar ao lado do ressoa.exe.
$out = Join-Path $build 'ressoa-instalador'
$payload = Join-Path $out 'carga'
if (Test-Path $payload) { Remove-Item $payload -Recurse -Force }
New-Item -ItemType Directory -Force -Path $payload | Out-Null
Copy-Item (Join-Path $bin 'ressoa.exe'), (Join-Path $bin 'ressoa-ui.exe') $payload
# A Apache-2.0 pede a licença e o aviso de crédito junto de cada cópia.
Copy-Item (Join-Path $repo 'LICENSE'), (Join-Path $repo 'NOTICE') $payload
Copy-Item (Join-Path $repo 'assets') (Join-Path $payload 'assets') -Recurse

# O ícone é o mesmo que o build do ressoa-ui embute (gerado em release\build\ressoa-ui\<hash>\out).
$icon = Get-ChildItem (Join-Path $bin 'build\ressoa-ui') -Recurse -Filter 'ressoa.ico' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $icon) { throw 'ícone ressoa.ico não encontrado no build do ressoa-ui' }

$exe = Join-Path $out "Ressoa-Instalador-$date-$commit.exe"
& $Makensis /V2 /INPUTCHARSET UTF8 "/DPAYLOAD=$payload" "/DICON=$($icon.FullName)" "/DVERSION=$version" "/DCOMMIT=$commit" "/DOUTFILE=$exe" (Join-Path $repo 'installer\ressoa.nsi')
if ($LASTEXITCODE -ne 0) { throw 'makensis falhou' }
Remove-Item $payload -Recurse -Force

$mb = [math]::Round((Get-Item $exe).Length / 1MB, 2)
Write-Host "Instalador: $exe ($mb MB)"
if ($mb -gt 20) { Write-Warning 'passou de 20 MB: o Discord sem Nitro não aceita o arquivo' }
