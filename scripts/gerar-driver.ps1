# Gera o driver de áudio do Ressoa (RessoaAudio.sys) assinado com certificado de TESTE, sem administrador.
# Uso: powershell -ExecutionPolicy Bypass -File scripts\gerar-driver.ps1 [-Configuracao Release|Debug] [-Analise] [-Amostra]
#   (sem parâmetros)  restaura o kit se faltar, compila, roda o InfVerif, gera o catálogo e assina.
#                     Saída: %USERPROFILE%\omplice-build\driver-build\pacote\ (RessoaAudio.sys, .inf, .cat) e ...\cert\ (certificado de teste).
#   -Analise          liga a análise de código do WDK (regras DriverRecommendedRules) e trata os avisos dela como erro.
#   -Amostra          compila, sem mudança nenhuma, o exemplo SimpleAudioSample da Microsoft (prova do kit: ver docs\specs\2026-12-14-driver-proprio.md, CA1).
#   -Diagnostico      build com RA_DIAG: cada stream grava suas estatísticas (disparos atrasados, leituras do motor de áudio fora de hora,
#                     contadores do cabo) em HKLM\SYSTEM\CurrentControlSet\Services\RessoaAudio\Diag ao fechar. SÓ para a VM de testes.
# Gravado em UTF-8 com BOM: sem ele o PowerShell 5.1 lê os acentos das mensagens como ANSI.
#
# O kit: o WDK e o SDK vêm dos pacotes NuGet da Microsoft (versão em driver\packages.config) e o MSBuild é o do Visual Studio
# Build Tools. O que o NuGet não traz é a cola do MSBuild para o toolset "WindowsKernelModeDriver10.0", que é o componente
# "Windows Driver Kit" do Visual Studio (um VSIX de 55 KB). Ele é baixado do CDN da Microsoft (hash fixado, tirado do manifesto
# do VS 17.14) e sobreposto a uma CÓPIA da pasta MSBuild\Microsoft\VC\v170 em %USERPROFILE%\omplice-build\driver-build\vctargets:
# nada é instalado nem alterado no Visual Studio, e nada pede administrador.
#
# Certificado de teste: autoassinado, criado na memória e gravado só em ...\driver-build\cert\ (nunca no repositório de
# certificados do Windows nem no de chaves do usuário: a assinatura é com a chave só na memória). Para a VM de testes,
# instale o .cer na VM (Root e TrustedPublisher) e ligue o modo de teste (bcdedit /set testsigning on) SÓ lá.
param(
    [ValidateSet('Release', 'Debug')][string]$Configuracao = 'Release',
    [switch]$Analise,
    [switch]$Amostra,
    [switch]$Diagnostico
)
$ErrorActionPreference = 'Stop'
$cronometro = [Diagnostics.Stopwatch]::StartNew()

$repo = Split-Path $PSScriptRoot
$driver = Join-Path $repo 'driver'
$build = Join-Path $env:USERPROFILE 'omplice-build'      # E: está quase cheio: tudo pesado fica em C:
$ferramentas = Join-Path $build 'tools'
$kit = Join-Path $build 'wdk'
$saida = Join-Path $build 'driver-build'
$vctargets = Join-Path $saida 'vctargets\v170'

# VSIX "Windows Driver Kit" (Microsoft.VisualStudio.WindowsDriverKit.Build 17.14.36705.7) e seu SHA-256, do manifesto do VS 17.14.
$vsixUrl = 'https://download.visualstudio.microsoft.com/download/pr/fa1259b6-3659-4a26-a8b4-c42d40b343ab/c53677dd5d56679c4298323fd12a1ec504cc05e9e346c0866b178955a9dcbf4b/payload.vsix'
$vsixSha256 = 'c53677dd5d56679c4298323fd12a1ec504cc05e9e346c0866b178955a9dcbf4b'
$nugetUrl = 'https://dist.nuget.org/win-x86-commandline/latest/nuget.exe'
$senhaTeste = 'ressoa-teste'                              # só protege o .pfx do certificado de teste

function Passo($texto) { Write-Host "==> $texto" -ForegroundColor Cyan }

# --- versão do kit (driver\packages.config é a fonte única) ---
[xml]$pacotes = Get-Content (Join-Path $driver 'packages.config')
$versao = ($pacotes.packages.package | Where-Object id -eq 'Microsoft.Windows.WDK.x64').version
$wdkPkg = Join-Path $kit "Microsoft.Windows.WDK.x64.$versao"
$sdkPkg = Join-Path $kit "Microsoft.Windows.SDK.CPP.$versao"

# --- 1. kit via NuGet ---
if (-not (Test-Path (Join-Path $wdkPkg 'c\Include'))) {
    Passo "restaurando o kit de driver $versao em $kit"
    $nuget = Join-Path $ferramentas 'nuget.exe'
    if (-not (Test-Path $nuget)) {
        New-Item -ItemType Directory -Force -Path $ferramentas | Out-Null
        Invoke-WebRequest $nugetUrl -OutFile $nuget -UseBasicParsing
    }
    $assinatura = Get-AuthenticodeSignature $nuget
    if ($assinatura.Status -ne 'Valid' -or $assinatura.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') {
        Remove-Item $nuget -Force
        throw 'nuget.exe sem assinatura válida da Microsoft; apagado'
    }
    New-Item -ItemType Directory -Force -Path $kit | Out-Null
    & $nuget restore (Join-Path $driver 'packages.config') -PackagesDirectory $kit -NonInteractive -Source 'https://api.nuget.org/v3/index.json' | Out-Null
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path (Join-Path $wdkPkg 'c\Include'))) { throw 'nuget restore falhou' }
}
$sdkVersao = (Get-ChildItem (Join-Path $sdkPkg 'c\Include') -Directory | Select-Object -First 1).Name    # ex.: 10.0.26100.0

# --- 2. Visual Studio Build Tools e a cola do toolset de driver ---
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'Visual Studio 2022 (Build Tools com o MSVC x64) não encontrado' }

$toolset = Join-Path $vctargets 'Platforms\x64\PlatformToolsets\WindowsKernelModeDriver10.0\Toolset.props'
if (-not (Test-Path $toolset)) {
    Passo 'montando o toolset de driver (cópia de MSBuild\Microsoft\VC\v170 + VSIX do WDK)'
    $vsix = Join-Path $saida 'wdk-build.vsix'
    New-Item -ItemType Directory -Force -Path $saida | Out-Null
    Invoke-WebRequest $vsixUrl -OutFile $vsix -UseBasicParsing
    if ((Get-FileHash $vsix -Algorithm SHA256).Hash -ne $vsixSha256.ToUpper()) {
        Remove-Item $vsix -Force
        throw 'hash do VSIX diferente do esperado; baixa recusada'
    }
    if (Test-Path $vctargets) { Remove-Item $vctargets -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $vctargets | Out-Null
    Copy-Item (Join-Path $vs 'MSBuild\Microsoft\VC\v170\*') $vctargets -Recurse -Force
    $extraido = Join-Path $saida 'wdk-build-vsix'
    if (Test-Path $extraido) { Remove-Item $extraido -Recurse -Force }
    Copy-Item $vsix "$vsix.zip" -Force
    Expand-Archive "$vsix.zip" -DestinationPath $extraido -Force
    Remove-Item "$vsix.zip" -Force
    Copy-Item (Join-Path $extraido 'Contents\MSBuild\Microsoft\VC\v170\*') $vctargets -Recurse -Force
    Remove-Item $extraido -Recurse -Force
}

# --- 3. ambiente de desenvolvedor do VS (msbuild, dumpbin) ---
& (Join-Path $vs 'Common7\Tools\Launch-VsDevShell.ps1') -Arch amd64 -HostArch amd64 -SkipAutomaticLocation | Out-Null
if (-not (Get-Command msbuild -ErrorAction SilentlyContinue)) { throw 'msbuild não está no PATH depois do Launch-VsDevShell' }

# Propriedades comuns do MSBuild: kit do NuGet, toolset montado acima, sem assinatura do MSBuild (o certificado de teste do
# MSBuild iria para o repositório de certificados do Windows; aqui a assinatura é do passo 8).
function Compilar($projeto, $configuracao, $propriedades) {
    $comuns = @(
        '-nologo', '-v:minimal', '-t:Rebuild', '-warnaserror',
        "-p:Configuration=$configuracao", '-p:Platform=x64',
        "-p:VCTargetsPath=$vctargets\",
        "-p:DirectoryBuildPropsPath=$(Join-Path $driver 'Directory.Build.props')",
        "-p:RessoaWdkDir=$kit", "-p:RessoaWdkVer=$versao",
        "-p:WindowsTargetPlatformVersion=$sdkVersao",
        '-p:Driver_SpectreMitigation=false', '-p:TargetVersion=Windows10', '-p:SignMode=Off'
    )
    msbuild $projeto @comuns @propriedades
    if ($LASTEXITCODE -ne 0) { throw "msbuild falhou ($projeto)" }
}

# --- Amostra da Microsoft (CA1): compila sem mudança de código ---
if ($Amostra) {
    $amostraSln = Join-Path $build 'driver-ref\samples\audio\simpleaudiosample\SimpleAudioSample.sln'
    if (-not (Test-Path $amostraSln)) {
        Passo 'baixando audio/simpleaudiosample (github.com/microsoft/Windows-driver-samples)'
        $ref = Join-Path $build 'driver-ref'
        New-Item -ItemType Directory -Force -Path $ref | Out-Null
        git clone --depth 1 --filter=blob:none --sparse --no-checkout https://github.com/microsoft/Windows-driver-samples.git (Join-Path $ref 'samples')
        git -C (Join-Path $ref 'samples') sparse-checkout set --no-cone /audio/simpleaudiosample /audio/sysvad /LICENSE
        git -C (Join-Path $ref 'samples') checkout
    }
    Passo "compilando o SimpleAudioSample da Microsoft ($Configuracao x64)"
    Compilar $amostraSln $Configuracao @('-p:InfVerif_AdditionalOptions=/samples')
    Write-Host ("Amostra compilada em {0:n1} s" -f $cronometro.Elapsed.TotalSeconds) -ForegroundColor Green
    return
}

# --- 4. compilar o RessoaAudio ---
$obj = Join-Path $saida "obj\$Configuracao\"
Passo "compilando o RessoaAudio ($Configuracao x64, aviso nível 4 como erro$(if ($Analise) { ', com análise de código' }))"
$extras = @("-p:IntDir=$obj", "-p:OutDir=$obj")
if ($Diagnostico) {
    $extras += '-p:RessoaDiag=1'
    Write-Host '    BUILD DE DIAGNOSTICO (RA_DIAG): só para a VM de testes, não vai para o instalador' -ForegroundColor Yellow
}
if ($Analise) {
    $regras = Join-Path $wdkPkg 'c\CodeAnalysis\DriverRecommendedRules.ruleset'
    $extras += '-p:RunCodeAnalysis=true', "-p:CodeAnalysisRuleSet=$regras", '-p:CodeAnalysisTreatWarningsAsErrors=true'
}
Compilar (Join-Path $driver 'RessoaAudio.vcxproj') $Configuracao $extras
$sys = Join-Path $obj 'RessoaAudio.sys'
$inf = Join-Path $obj 'RessoaAudio.inf'
if (-not (Test-Path $sys) -or -not (Test-Path $inf)) { throw 'o build não gerou RessoaAudio.sys e RessoaAudio.inf' }

# --- 5. HVCI: lê o cabeçalho PE (integridade de código ligada, NX, nenhuma seção gravável e executável) ---
Passo 'conferindo a imagem para integridade de memória (HVCI)'
$pe = [IO.File]::ReadAllBytes($sys)
$opt = [BitConverter]::ToInt32($pe, 0x3C) + 24
$dll = [BitConverter]::ToUInt16($pe, $opt + 70)
$alinhamento = [BitConverter]::ToUInt32($pe, $opt + 32)
if (-not ($dll -band 0x0080)) { throw 'a imagem não tem IMAGE_DLLCHARACTERISTICS_FORCE_INTEGRITY (/INTEGRITYCHECK)' }
if (-not ($dll -band 0x0100)) { throw 'a imagem não é NX_COMPAT' }
if ($alinhamento -lt 0x1000) { throw "alinhamento de seção $alinhamento menor que uma página" }
$secoes = [BitConverter]::ToUInt16($pe, $opt - 18)
$tabela = $opt + [BitConverter]::ToUInt16($pe, $opt - 4)
for ($i = 0; $i -lt $secoes; $i++) {
    $s = $tabela + 40 * $i
    $nome = [Text.Encoding]::ASCII.GetString($pe, $s, 8).TrimEnd([char]0)
    $car = [BitConverter]::ToUInt32($pe, $s + 36)
    if (($car -band 0x20000000) -and ($car -band 0x80000000)) { throw "seção $nome é gravável e executável" }
}
Write-Host "    FORCE_INTEGRITY e NX_COMPAT ligados; $secoes seções, nenhuma W+X"

# --- 6. pacote, InfVerif ---
$pacote = Join-Path $saida 'pacote'
if (Test-Path $pacote) { Remove-Item $pacote -Recurse -Force }
New-Item -ItemType Directory -Force -Path $pacote | Out-Null
Copy-Item $sys, $inf $pacote

$infverif = Join-Path $wdkPkg "c\tools\$sdkVersao\x64\infverif.exe"
$inf2cat = Join-Path $wdkPkg "c\bin\$sdkVersao\x86\Inf2Cat.exe"
$signtool = Join-Path $sdkPkg "c\bin\$sdkVersao\x64\signtool.exe"

Passo 'InfVerif /w'
& $infverif /w (Join-Path $pacote 'RessoaAudio.inf')
if ($LASTEXITCODE -ne 0) { throw 'InfVerif reprovou o INF' }

# --- 7. certificado de teste (em memória; só vira arquivo em ...\cert\) ---
$certDir = Join-Path $saida 'cert'
$pfx = Join-Path $certDir 'RessoaAudioTeste.pfx'
if (-not (Test-Path $pfx)) {
    Passo 'criando o certificado de teste (fica só em driver-build\cert, não entra no repositório de certificados)'
    New-Item -ItemType Directory -Force -Path $certDir | Out-Null
    $rsa = [Security.Cryptography.RSA]::Create(3072)
    $pedido = New-Object Security.Cryptography.X509Certificates.CertificateRequest 'CN=Ressoa Audio (teste)', $rsa, ([Security.Cryptography.HashAlgorithmName]::SHA256), ([Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $pedido.CertificateExtensions.Add((New-Object Security.Cryptography.X509Certificates.X509KeyUsageExtension ([Security.Cryptography.X509Certificates.X509KeyUsageFlags]::DigitalSignature), $true))
    $usos = New-Object Security.Cryptography.OidCollection
    [void]$usos.Add((New-Object Security.Cryptography.Oid '1.3.6.1.5.5.7.3.3'))     # assinatura de código
    $pedido.CertificateExtensions.Add((New-Object Security.Cryptography.X509Certificates.X509EnhancedKeyUsageExtension $usos, $true))
    $certificado = $pedido.CreateSelfSigned([DateTimeOffset]::UtcNow.AddDays(-1), [DateTimeOffset]::UtcNow.AddYears(5))
    [IO.File]::WriteAllBytes($pfx, $certificado.Export([Security.Cryptography.X509Certificates.X509ContentType]::Pfx, $senhaTeste))
    [IO.File]::WriteAllBytes((Join-Path $certDir 'RessoaAudioTeste.cer'), $certificado.Export([Security.Cryptography.X509Certificates.X509ContentType]::Cert))
    $certificado.Dispose()
    $rsa.Dispose()
}

# --- 8. assinar o .sys, gerar o catálogo, assinar o catálogo ---
# Set-AuthenticodeSignature com a chave só na memória (EphemeralKeySet): o "signtool sign /f" importa o .pfx e deixa a chave
# privada gravada em %APPDATA%\Microsoft\Crypto\Keys, o que é instalar a chave de teste na máquina.
function Assinar($arquivo) {
    $certificado = New-Object Security.Cryptography.X509Certificates.X509Certificate2 $pfx, $senhaTeste, ([Security.Cryptography.X509Certificates.X509KeyStorageFlags]::EphemeralKeySet)
    $resultado = Set-AuthenticodeSignature -FilePath $arquivo -Certificate $certificado -HashAlgorithm SHA256
    $certificado.Dispose()
    # O status é "UnknownError" porque a raiz de teste não é confiável (esperado); o que importa é a assinatura ter sido gravada.
    if (-not $resultado.SignerCertificate) { throw "falha ao assinar ${arquivo}: $($resultado.StatusMessage)" }
}

Passo 'assinando RessoaAudio.sys, gerando o catálogo (Inf2Cat) e assinando o .cat'
$arquivoSys = Join-Path $pacote 'RessoaAudio.sys'
Assinar $arquivoSys
& $inf2cat "/driver:$pacote" '/os:10_CO_X64,10_NI_X64,10_GE_X64' /verbose
if ($LASTEXITCODE -ne 0) { throw 'Inf2Cat falhou' }
$arquivoCat = Join-Path $pacote 'RessoaAudio.cat'
Assinar $arquivoCat

# --- 9. verificação: tem de aparecer a assinatura de teste; "raiz não confiável" é o esperado ---
Passo 'signtool verify /pa (a raiz de teste não é confiável por desenho)'
$ErrorActionPreference = 'Continue'      # o signtool escreve o erro de raiz não confiável no stderr
foreach ($arquivo in $arquivoSys, $arquivoCat) {
    $texto = (& $signtool verify /pa /v $arquivo 2>&1 | Out-String)
    if ($texto -notmatch 'Issued to: Ressoa Audio \(teste\)') { throw "assinatura de teste não encontrada em ${arquivo}`n$texto" }
    $motivo = if ($texto -match 'not trusted') { 'raiz de teste não confiável (esperado)' } else { 'verificação passou' }
    Write-Host ("    {0}: assinado por 'Ressoa Audio (teste)'; {1}" -f (Split-Path $arquivo -Leaf), $motivo)
}
$ErrorActionPreference = 'Stop'

Write-Host ''
Write-Host "Pacote assinado (teste) em $pacote" -ForegroundColor Green
Get-ChildItem $pacote | ForEach-Object { Write-Host ("    {0}  {1:n0} bytes" -f $_.Name, $_.Length) }
Write-Host "Certificado de teste (instalar só na VM): $(Join-Path $certDir 'RessoaAudioTeste.cer')"
Write-Host ("Tempo: {0:n1} s" -f $cronometro.Elapsed.TotalSeconds)
