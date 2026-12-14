# Gera o executável do main e instala no computador (sem admin, sem abrir janela na frente).
# Regra do projeto: todo desenvolvimento vai para o main; depois de juntar no main, rode este script.
# Uso: powershell -ExecutionPolicy Bypass -File scripts\instalar.ps1
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
$branch = git -C $repo rev-parse --abbrev-ref HEAD
if ($branch -ne 'main') { throw "o instalador só publica o main (branch atual: $branch)" }
if (git -C $repo status --porcelain) { throw 'há mudanças sem commit; faça o commit no main antes de instalar' }

$env:CARGO_TARGET_DIR = 'C:\Users\Evandro\omplice-build\target-ressoa'
cargo build --release -p ressoa -p ressoa-ui --manifest-path (Join-Path $repo 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'build falhou' }
$bin = Join-Path $env:CARGO_TARGET_DIR 'release'
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Ressoa'

if (-not (Test-Path (Join-Path $dest 'ressoa.exe'))) {
    & (Join-Path $bin 'ressoa.exe') install
} else {
    # Fecha a interface (o arquivo fica preso enquanto ela está aberta) e para o motor.
    Get-Process ressoa-ui -ErrorAction SilentlyContinue | ForEach-Object {
        [void]$_.CloseMainWindow(); [void]$_.WaitForExit(4000)
        if (-not $_.HasExited) { Stop-Process -Id $_.Id }
    }
    & (Join-Path $dest 'ressoa.exe') stop | Out-Null
    for ($i = 0; $i -lt 20 -and (Get-Process ressoa -ErrorAction SilentlyContinue); $i++) { Start-Sleep -Milliseconds 250 }
    Copy-Item (Join-Path $bin 'ressoa.exe'), (Join-Path $bin 'ressoa-ui.exe') $dest -Force
    $assets = Join-Path $dest 'assets'
    if (Test-Path $assets) { Remove-Item $assets -Recurse -Force }
    Copy-Item (Join-Path $repo 'assets') $assets -Recurse
}

# Sobe o supervisor desligado do terminal e sem janela (ressoa.exe não tem janela).
$exe = Join-Path $dest 'ressoa.exe'
[void](Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "`"$exe`""; CurrentDirectory = $dest })
Start-Sleep -Seconds 6
& $exe status
Write-Host "Instalado: $(git -C $repo log -1 --format='%h %s')"
