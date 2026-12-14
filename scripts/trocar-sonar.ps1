# Troca o SteelSeries Sonar pelo Ressoa (ou desfaz a troca com -Desfazer). Sem admin.
# O que muda, com backup em %LOCALAPPDATA%\Ressoa\backup-sonar.json (gravado só na primeira troca):
#  - desliga o Sonar nas configurações do GG (sub_apps.is_enabled no ggez.db); o inicializador do GG, que
#    roda elevado e reabre o que for morto à força, encerra o Sonar e não o reabre;
#  - fecha o GG pela janela de encerramento dele e desliga o "iniciar com o Windows" (settings.shouldAutoStart);
#  - desliga a redireção do APO do Sonar (kSet_*RedirectionState* = 0 em todos os stores), para o APO
#    não tocar os canais no fone junto com o Ressoa.
# Autor: Evandro. Requer: Python 3 (módulo sqlite3 da biblioteca padrão) no PATH.
param([switch]$Desfazer)
$ErrorActionPreference = 'Stop'

$apo = 'HKLM:\SOFTWARE\SteelSeries ApS\Sonar.APO'
$ggDir = 'C:\ProgramData\SteelSeries\GG\db'
$ggExe = 'C:\Program Files\SteelSeries\GG\SteelSeriesGGEZ.exe'
$dir = Join-Path $env:LOCALAPPDATA 'Ressoa'
$backup = Join-Path $dir 'backup-sonar.json'

Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class GgWindow {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  // Posts WM_CLOSE to the "steelseriesShutdownWindow" of process `pid` (GG's own clean-exit path).
  public static int Close(uint pid) {
    int n = 0;
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      var c = new StringBuilder(64); GetClassName(h, c, 64);
      if (p == pid && c.ToString() == "steelseriesShutdownWindow") { PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero); n++; }
      return true; }, IntPtr.Zero);
    return n;
  }
}
"@

function Get-RedirectionValues {
    Get-ChildItem -Path $apo -Recurse | ForEach-Object {
        $key = $_
        foreach ($name in $key.GetValueNames()) {
            if ($name -match '^kSet_(Capture)?StreamRedirectionState2?$') {
                [pscustomobject]@{ Path = $key.PSPath; Name = $name; Value = [int]$key.GetValue($name) }
            }
        }
    }
}

function Invoke-GgDb([string]$db, [string]$sql) {
    $py = "import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); r=c.execute(sys.argv[2]).fetchall(); c.commit(); print(r[0][0] if r else '')"
    $out = & python -c $py (Join-Path $ggDir $db) $sql
    if ($LASTEXITCODE -ne 0) { throw "falha no banco do GG ($db): $sql" }
    return $out
}

function Wait-Gone([string[]]$names, [int]$seconds) {
    for ($i = 0; $i -lt $seconds; $i++) {
        if (-not (Get-Process -Name $names -ErrorAction SilentlyContinue)) { return }
        Start-Sleep -Seconds 1
    }
    $left = Get-Process -Name $names -ErrorAction SilentlyContinue
    throw "ainda aberto: $($left.ProcessName -join ', ')"
}

function Stop-SonarAndGG {
    Invoke-GgDb 'ggez.db' "update sub_apps set is_enabled=0 where name='sonar'" | Out-Null
    Wait-Gone 'SteelSeriesSonar' 20
    foreach ($p in Get-Process -Name 'SteelSeriesGG' -ErrorAction SilentlyContinue) { [void][GgWindow]::Close([uint32]$p.Id) }
    Wait-Gone 'SteelSeriesGG' 20
}

if (-not $Desfazer) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    if (-not (Test-Path $backup)) {
        $state = [pscustomobject]@{
            data = (Get-Date).ToString('s')
            apo = @(Get-RedirectionValues)
            shouldAutoStart = (Invoke-GgDb 'database.db' "select value from settings where key='shouldAutoStart'")
            sonarEnabled = (Invoke-GgDb 'ggez.db' "select is_enabled from sub_apps where name='sonar'")
        }
        $state | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 $backup
        Write-Host "Backup gravado em $backup"
    }
    Stop-SonarAndGG
    Invoke-GgDb 'database.db' "update settings set value='false' where key='shouldAutoStart'" | Out-Null
    foreach ($v in Get-RedirectionValues) { Set-ItemProperty -Path $v.Path -Name $v.Name -Value 0 -Type DWord }
    Write-Host 'Sonar desligado: Sonar desativado no GG, GG fechado, sem início automático, redireção do APO zerada.'
    exit 0
}

if (-not (Test-Path $backup)) { throw "sem backup em $backup; nada a desfazer" }
$state = Get-Content -Raw $backup | ConvertFrom-Json
$ressoa = Join-Path $env:LOCALAPPDATA 'Programs\Ressoa\ressoa.exe'
if (Test-Path $ressoa) { & $ressoa uninstall | Out-Host }
foreach ($v in $state.apo) { Set-ItemProperty -Path $v.Path -Name $v.Name -Value ([int]$v.Value) -Type DWord }
$auto = "$($state.shouldAutoStart)" -replace "'", "''"
Invoke-GgDb 'database.db' "update settings set value='$auto' where key='shouldAutoStart'" | Out-Null
Invoke-GgDb 'ggez.db' "update sub_apps set is_enabled=$([int]$state.sonarEnabled) where name='sonar'" | Out-Null
# Abre o GG se o inicializador não estiver residente. Se estiver (ele roda elevado e não recebe pedidos de
# um processo comum), o GG e o Sonar só voltam no próximo logon, pela chave Run do próprio GG.
Start-Process -FilePath $ggExe -ArgumentList '-dataPath="C:\ProgramData\SteelSeries\GG"', '-dbEnv=production'
Remove-Item $backup
Write-Host 'Sonar restaurado: Sonar ativado no GG, redireção do APO e início automático de volta.'
Write-Host 'Se o GG não abrir em 30 segundos, reinicie o Windows (ou saia e entre de novo) para ele voltar.'
