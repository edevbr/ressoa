# Publica uma versão nova do Ressoa: gera o instalador do main, cria o release no GitHub (edevbr/ressoa),
# assina o manifesto de atualização e publica no site (push no ressoa-site, que faz o deploy sozinho).
# Uso:
#   powershell -ExecutionPolicy Bypass -File scripts\publicar-versao.ps1 -Notas "Novidade 1`nCorreção 2" [-Obrigatoria] [-Simular]
#   (uma novidade por linha; dentro do PowerShell também vale -Notas "Novidade 1","Correção 2")
#   -Obrigatoria  quem tiver versão anterior a esta fica com a tela travada até atualizar (casos críticos)
#   -Simular      faz tudo, menos o release e o push; grava o manifesto em %TEMP%\ressoa-publicar-simulacao
#   -ExportarChave <arquivo.7z>  cópia da chave de assinatura num 7z com senha (pede a senha), para o backup
#   -ImportarChave <arquivo.blob> restaura a chave a partir do arquivo de dentro desse 7z (PC novo)
# A chave fica no repositório de chaves do Windows deste usuário (CNG, nome Ressoa-Atualizacao). Sem ela, nenhuma
# atualização nova é aceita pelo app: guarde a cópia exportada.
# Gravado em UTF-8 com BOM: sem ele o PowerShell 5.1 lê os acentos como ANSI.
param(
    [string[]]$Notas,
    [switch]$Obrigatoria,
    [switch]$Simular,
    [string]$ExportarChave,
    [string]$ImportarChave,
    [string]$Makensis
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$NomeChave = 'Ressoa-Atualizacao'
$Repo = Split-Path $PSScriptRoot
$Site = Join-Path $Repo 'site'
$GithubRepo = 'edevbr/ressoa'
$Utf8 = New-Object System.Text.UTF8Encoding($false)

function Abrir-Chave {
    if (-not [Security.Cryptography.CngKey]::Exists($NomeChave)) {
        throw "chave $NomeChave não encontrada neste usuário; restaure com -ImportarChave"
    }
    [Security.Cryptography.CngKey]::Open($NomeChave)
}

function Exportar-Chave([string]$destino) {
    $blob = (Abrir-Chave).Export([Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob)
    $tmp = Join-Path $env:TEMP 'ressoa-atualizacao.blob'
    [IO.File]::WriteAllBytes($tmp, $blob)
    try {
        & 7z a -t7z -mhe=on -p $destino $tmp | Out-Null
        if ($LASTEXITCODE -ne 0) { throw '7z falhou' }
    } finally { Remove-Item $tmp -Force }
    Write-Host "Chave exportada em $destino (guarde junto com a senha)."
}

function Importar-Chave([string]$origem) {
    if ([Security.Cryptography.CngKey]::Exists($NomeChave)) { throw "a chave $NomeChave já existe neste usuário" }
    $p = New-Object Security.Cryptography.CngKeyCreationParameters
    $p.ExportPolicy = [Security.Cryptography.CngExportPolicies]::AllowPlaintextExport
    $formato = [Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob.Format
    $p.Parameters.Add((New-Object Security.Cryptography.CngProperty($formato, [IO.File]::ReadAllBytes($origem), 'None')))
    [void][Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, $NomeChave, $p)
    Write-Host "Chave $NomeChave restaurada."
}

function Assinar([string]$texto) {
    $ecdsa = New-Object Security.Cryptography.ECDsaCng(Abrir-Chave)
    $ecdsa.HashAlgorithm = [Security.Cryptography.CngAlgorithm]::Sha256
    $bytes = $Utf8.GetBytes($texto)
    $assinatura = $ecdsa.SignData($bytes)
    if (-not $ecdsa.VerifyData($bytes, $assinatura)) { throw 'a assinatura não confere' }
    [Convert]::ToBase64String($assinatura)
}

function Comparar-Versao([string]$a, [string]$b) {
    $pa = $a.Split('.') | ForEach-Object { [int]$_ }
    $pb = $b.Split('.') | ForEach-Object { [int]$_ }
    for ($i = 0; $i -lt [Math]::Max($pa.Count, $pb.Count); $i++) {
        $x = if ($i -lt $pa.Count) { $pa[$i] } else { 0 }
        $y = if ($i -lt $pb.Count) { $pb[$i] } else { 0 }
        if ($x -ne $y) { return [Math]::Sign($x - $y) }
    }
    0
}

function Ler-Minima([string]$manifesto) {
    if (-not (Test-Path $manifesto)) { return '0.0.0' }
    $envelope = [IO.File]::ReadAllText($manifesto, $Utf8) | ConvertFrom-Json
    ($envelope.dados | ConvertFrom-Json).minima
}

function Conferir-Repos {
    if ((git -C $Site rev-parse --abbrev-ref HEAD) -ne 'main') { throw 'o site precisa estar no main' }
    if (git -C $Site status --porcelain) { throw 'há mudanças sem commit no site' }
    git -C $Site pull --ff-only -q origin main
    if ($LASTEXITCODE -ne 0) { throw 'não foi possível atualizar o site do Gitea' }
    gh auth status -h github.com 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'gh sem login no github.com' }
}

function Gerar-Instalador {
    $params = @{}
    if ($Makensis) { $params.Makensis = $Makensis }
    & (Join-Path $PSScriptRoot 'gerar-instalador.ps1') @params | Out-Host
    $date = git -C $Repo log -1 --format=%cd --date=format:%Y.%m.%d
    $count = git -C $Repo rev-list --count HEAD
    $commit = git -C $Repo rev-parse --short HEAD
    $exe = Join-Path $env:USERPROFILE "omplice-build\ressoa-instalador\Ressoa-Instalador-$date-$commit.exe"
    if (-not (Test-Path $exe)) { throw "instalador não encontrado: $exe" }
    @{ Versao = "$date.$count"; Exe = $exe }
}

function Montar-Dados($versao, $url, $tamanho, $sha256, $minima) {
    # Ordem fixa e texto compacto: a assinatura vale para estes bytes exatos.
    [ordered]@{
        versao = $versao; publicada = (Get-Date -Format 'yyyy-MM-dd'); minima = $minima
        obrigatoria = [bool]$Obrigatoria; url = $url; tamanho = $tamanho; sha256 = $sha256; notas = @($Notas)
    }
}

function Gravar-Site($destino, $dados, $textoDados, $assinatura) {
    $envelope = [ordered]@{ dados = $textoDados; assinatura = $assinatura }
    New-Item -ItemType Directory -Force -Path (Join-Path $destino 'public'), (Join-Path $destino 'src\data') | Out-Null
    [IO.File]::WriteAllText((Join-Path $destino 'public\atualizacao.json'), ($envelope | ConvertTo-Json -Compress), $Utf8)
    $listaArq = Join-Path $Site 'src\data\versoes.json'
    $lista = @()
    if (Test-Path $listaArq) {
        # O ConvertFrom-Json do PowerShell 5.1 devolve a lista inteira como um objeto só: o ForEach a desembrulha.
        $lista = @([IO.File]::ReadAllText($listaArq, $Utf8) | ConvertFrom-Json | ForEach-Object { $_ } | Where-Object { $_.versao })
    }
    $item = [ordered]@{
        versao = $dados.versao; publicada = $dados.publicada; obrigatoria = $dados.obrigatoria
        url = $dados.url; tamanho = $dados.tamanho; sha256 = $dados.sha256; notas = $dados.notas
    }
    $nova = @($item) + $lista
    [IO.File]::WriteAllText((Join-Path $destino 'src\data\versoes.json'), (ConvertTo-Json -InputObject $nova -Depth 5), $Utf8)
}

function Criar-Release($versao, $exe, $nomeArquivo) {
    $copia = Join-Path (Split-Path $exe) $nomeArquivo
    Copy-Item $exe $copia -Force
    $texto = ($Notas | ForEach-Object { "- $_" }) -join "`n"
    if ($Obrigatoria) { $texto = "Atualização obrigatória.`n`n$texto" }
    $texto += "`n`n## Code signing policy`nFree code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/). Política completa: https://github.com/$GithubRepo#code-signing-policy"
    gh release create "v$versao" $copia --repo $GithubRepo --title "Ressoa $versao" --notes $texto
    if ($LASTEXITCODE -ne 0) { throw 'falha ao criar o release no GitHub' }
}

function Publicar-Site($versao) {
    git -C $Site add public/atualizacao.json src/data/versoes.json
    $tipo = if ($Obrigatoria) { ' (obrigatória)' } else { '' }
    git -C $Site commit -q -m "versão $versao$tipo"
    git -C $Site push -q origin main
    if ($LASTEXITCODE -ne 0) { throw 'falha no push do site' }
}

if ($ExportarChave) { Exportar-Chave $ExportarChave; exit 0 }
if ($ImportarChave) { Importar-Chave $ImportarChave; exit 0 }
# Com -File o PowerShell não separa listas: cada linha vira uma novidade.
$Notas = @($Notas | ForEach-Object { $_ -split "`r?`n" } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
if (-not $Notas) { throw 'informe as novidades com -Notas "..."' }

[void](Abrir-Chave)
Conferir-Repos
$manifesto = Join-Path $Site 'public\atualizacao.json'
$gerado = Gerar-Instalador
$versao = $gerado.Versao
$anterior = if (Test-Path $manifesto) {
    ([IO.File]::ReadAllText($manifesto, $Utf8) | ConvertFrom-Json).dados | ConvertFrom-Json
}
if ($anterior -and (Comparar-Versao $versao $anterior.versao) -le 0) {
    throw "a versão $versao não é mais nova que a publicada ($($anterior.versao)); faça um commit novo no main"
}
$minima = if ($Obrigatoria) { $versao } else { Ler-Minima $manifesto }
$nomeArquivo = "Ressoa-Instalador-$versao.exe"
$url = "https://github.com/$GithubRepo/releases/download/v$versao/$nomeArquivo"
$tamanho = (Get-Item $gerado.Exe).Length
$sha256 = (Get-FileHash $gerado.Exe -Algorithm SHA256).Hash.ToLowerInvariant()
$dados = Montar-Dados $versao $url $tamanho $sha256 $minima
$textoDados = $dados | ConvertTo-Json -Compress -Depth 5
$assinatura = Assinar $textoDados

if ($Simular) {
    $destino = Join-Path $env:TEMP 'ressoa-publicar-simulacao'
    Gravar-Site $destino $dados $textoDados $assinatura
    Write-Host "Simulação: versão $versao, mínima $minima, $tamanho bytes. Arquivos em $destino"
    exit 0
}
Criar-Release $versao $gerado.Exe $nomeArquivo
Gravar-Site $Site $dados $textoDados $assinatura
Publicar-Site $versao
Write-Host "Publicado: Ressoa $versao$(if ($Obrigatoria) { ' (obrigatória)' }). O site atualiza em alguns minutos."
