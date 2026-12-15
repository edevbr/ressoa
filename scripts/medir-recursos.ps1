# Mede CPU (% de um núcleo) e memória dos processos ressoa.exe (supervisor e motor) durante N segundos; com
# -Processos ressoa,audiodg mede também o audiodg (o engine do Windows).
# A CPU vem de QueryProcessCycleTime (ciclos do TSC), não de TotalProcessorTime: o Windows contabiliza o tempo
# por thread nos ticks de 15,6 ms, e uma thread de áudio que acorda a cada 10 ms é cobrada a mais ou a menos
# conforme a fase (medido aqui: 5 a 58 ms/s na mesma thread). O processo é aberto só com PROCESS_QUERY_LIMITED_INFORMATION,
# o que basta para o audiodg. Uso: scripts\medir-recursos.ps1 [-Segundos 60] [-Processos ressoa,audiodg]
param([int]$Segundos = 60, [string[]]$Processos = @('ressoa'))
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Ciclos {
  [DllImport("kernel32.dll")] public static extern bool QueryProcessCycleTime(IntPtr h, out ulong c);
  [DllImport("kernel32.dll")] public static extern IntPtr OpenProcess(uint acesso, bool herda, int pid);
  [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);
}
"@
$mhz = (Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0').'~MHz'
function Ler($p) { $h = [Ciclos]::OpenProcess(0x1000, $false, $p.Id); $c = 0; [void][Ciclos]::QueryProcessCycleTime($h, [ref]$c); [void][Ciclos]::CloseHandle($h); $c }
$procs = Get-Process $Processos -ErrorAction Stop
$antes = @{}
foreach ($p in $procs) { $antes[$p.Id] = Ler $p }
Start-Sleep -Seconds $Segundos
$total = 0.0
foreach ($p in $procs) {
    $cpu = ((Ler $p) - $antes[$p.Id]) / ($mhz * 1e6 * $Segundos) * 100
    $total += $cpu
    $p.Refresh()
    '{0,-8} {1,6} {2,6:N2}% de um núcleo  working set {3,6:N1} MB  privado {4,6:N1} MB' -f $p.ProcessName, $p.Id, $cpu, ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB)
}
'Total: {0:N2}% de um núcleo em {1} s (TSC {2} MHz)' -f $total, $Segundos, $mhz
