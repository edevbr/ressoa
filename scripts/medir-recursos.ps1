# Mede CPU (% de um núcleo) e memória dos processos ressoa.exe (supervisor e motor) durante N segundos.
# A CPU vem de QueryProcessCycleTime (ciclos do TSC), não de TotalProcessorTime: o Windows contabiliza o tempo
# por thread nos ticks de 15,6 ms, e uma thread de áudio que acorda a cada 10 ms é cobrada a mais ou a menos
# conforme a fase (medido aqui: 5 a 58 ms/s na mesma thread). Uso: scripts\medir-recursos.ps1 [-Segundos 60]
param([int]$Segundos = 60)
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Ciclos {
  [DllImport("kernel32.dll")] public static extern bool QueryProcessCycleTime(IntPtr h, out ulong c);
}
"@
$mhz = (Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0').'~MHz'
$procs = Get-Process ressoa -ErrorAction Stop
$antes = @{}
foreach ($p in $procs) { $c = 0; [void][Ciclos]::QueryProcessCycleTime($p.Handle, [ref]$c); $antes[$p.Id] = $c }
Start-Sleep -Seconds $Segundos
$total = 0.0
foreach ($p in $procs) {
    $c = 0; [void][Ciclos]::QueryProcessCycleTime($p.Handle, [ref]$c)
    $cpu = ($c - $antes[$p.Id]) / ($mhz * 1e6 * $Segundos) * 100
    $total += $cpu
    $p.Refresh()
    '{0,6} {1,6:N2}% de um núcleo  working set {2,6:N1} MB  privado {3,6:N1} MB' -f $p.Id, $cpu, ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB)
}
'Total: {0:N2}% de um núcleo em {1} s (TSC {2} MHz)' -f $total, $Segundos, $mhz
