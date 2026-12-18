[CmdletBinding()]
# VIctory Bogdy V2.4: checks, before the game starts, the files and Windows features the program needs and
# fetches the ones that can be fetched safely. Used by PLAY_AMD.ps1 / PREPARE_AMD.ps1 (and START_PACKAGE.cmd).
#
# What is fetched (only when the file is missing, only from its maker, and only if the SHA-256 is the
# pinned one - the same pins as the launcher's providers.rs and scripts\PACKAGE_AMD.ps1; nothing is
# installed system-wide, files go beside victory-amd.exe):
#   fsr\amd_fidelityfx_*_dx12.dll   AMD FidelityFX SDK 2.4.0 signed binaries (GitHub, pinned commit)
#   D3D12\D3D12Core.dll             Microsoft DirectX Agility SDK 1.620.2 (NuGet package, then the file)
#   SDL3.dll                        SDL 3.4.22 official release zip (GitHub), the DLL is pinned
# What is only reported (needs the player: admin rights / their own choice): Visual C++ Redistributable
# x64, Windows older than 10 2004 (build 19041), a GPU that is not AMD Radeon / NVIDIA, game folder.
# NVIDIA DLSS files are never fetched here (the launcher downloads them from NVIDIA).
#
# Exit code: 0 = everything needed is there; 1 = something required is still missing (message printed).
# Switch off the downloads with -NoDownload or VICTORY_NO_AUTO_DEPS=1 (offline PCs): it then only reports.
param(
    # Folder of victory-amd.exe (default: the parent of this script's folder).
    [string]$Root,
    [switch]$NoDownload,
    [ValidateSet('auto', 'es', 'en')][string]$Language = 'auto',
    # Only check the files (no Windows/GPU lines): for scripts that print their own header.
    [switch]$FilesOnly
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if ([string]::IsNullOrWhiteSpace($Root)) { $Root = Split-Path $PSScriptRoot -Parent }
if ($env:VICTORY_NO_AUTO_DEPS -eq '1') { $NoDownload = $true }
if ($Language -eq 'auto') { $Language = if ((Get-Culture).TwoLetterISOLanguageName -eq 'es') { 'es' } else { 'en' } }
function T([string]$es, [string]$en) { if ($Language -eq 'es') { $es } else { $en } }

# Pinned (checked 2026-12-11; identical to the launcher's providers.rs and PACKAGE_AMD.ps1).
$fsrBase = 'https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX/signedbin'
$d3d12Url = 'https://www.nuget.org/api/v2/package/Microsoft.Direct3D.D3D12/1.620.2'
$d3d12Package = '70489669c2bbeaf318b62d72b0ac3e753d521387bfc848c9763791c4e920bfcc'
$d3d12Entry = 'build/native/bin/x64/D3D12Core.dll'
$sdlUrl = 'https://github.com/libsdl-org/SDL/releases/download/release-3.4.22/SDL3-3.4.22-win32-x64.zip'
$pins = [ordered]@{
    'D3D12\D3D12Core.dll'                         = '70a6d47d335b4a15180544c01a35b84474522a369dc582d85fe057313a3aeaa0'
    'fsr\amd_fidelityfx_loader_dx12.dll'          = 'e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb'
    'fsr\amd_fidelityfx_upscaler_dx12.dll'        = 'aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace'
    'fsr\amd_fidelityfx_framegeneration_dx12.dll' = 'e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6'
    'SDL3.dll'                                    = '6cffcf8abea2d0368ac7685e1e9bdf02a4f8d02bc33f623801f5898de70c9aa1'
}

function Get-Sha256([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }
function Test-Present([string]$Path) { (Test-Path -LiteralPath $Path -PathType Leaf) -and ((Get-Item -LiteralPath $Path).Length -gt 0) }

function Save-Verified([string]$Target, [byte[]]$Bytes, [string]$Sha) {
    $got = [BitConverter]::ToString([Security.Cryptography.SHA256]::HashData($Bytes)).Replace('-', '').ToLowerInvariant()
    if ($got -ne $Sha) { throw (T "la descarga no coincide con el SHA-256 esperado ($got)" "the download does not match the expected SHA-256 ($got)") }
    New-Item -ItemType Directory -Force (Split-Path -Parent $Target) | Out-Null
    $part = "$Target.$PID.part"
    [IO.File]::WriteAllBytes($part, $Bytes)
    Move-Item -LiteralPath $part -Destination $Target -Force
}
function Get-Bytes([string]$Url, [string]$ExpectedPackageSha) {
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("victory-dep-$PID-" + [guid]::NewGuid().ToString('N'))
    try {
        Invoke-WebRequest -Uri $Url -OutFile $tmp -UseBasicParsing -TimeoutSec 180 -MaximumRedirection 5
        if ((Get-Item -LiteralPath $tmp).Length -gt 128MB) { throw 'download too large' }
        if ($ExpectedPackageSha -and (Get-Sha256 $tmp) -ne $ExpectedPackageSha) { throw (T 'el paquete oficial no es el esperado' 'the official package is not the expected one') }
        return , [IO.File]::ReadAllBytes($tmp)
    } finally { Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue }
}
function Get-ZipEntryBytes([byte[]]$Zip, [string]$Entry) {
    Add-Type -AssemblyName System.IO.Compression
    $ms = [IO.MemoryStream]::new($Zip)
    $archive = [IO.Compression.ZipArchive]::new($ms)
    try {
        $e = $archive.GetEntry($Entry)
        if (-not $e) { throw "$Entry not in the package" }
        if ($e.Length -gt 64MB) { throw 'entry too large' }
        $out = [IO.MemoryStream]::new()
        $s = $e.Open(); try { $s.CopyTo($out) } finally { $s.Dispose() }
        return , $out.ToArray()
    } finally { $archive.Dispose(); $ms.Dispose() }
}

function Install-Dep([string]$Rel) {
    $target = Join-Path $Root $Rel
    $sha = $pins[$Rel]
    switch -Wildcard ($Rel) {
        'fsr\*' { Save-Verified $target (Get-Bytes "$fsrBase/$(Split-Path -Leaf $Rel)" $null) $sha }
        'D3D12\D3D12Core.dll' { Save-Verified $target (Get-ZipEntryBytes (Get-Bytes $d3d12Url $d3d12Package) $d3d12Entry) $sha }
        'SDL3.dll' { Save-Verified $target (Get-ZipEntryBytes (Get-Bytes $sdlUrl $null) 'SDL3.dll') $sha }
    }
}

$problems = New-Object System.Collections.Generic.List[string]

# 1) Windows and GPU (information only, never blocks).
if (-not $FilesOnly) {
    try {
        $build = [Environment]::OSVersion.Version.Build
        if ($build -lt 19041) { Write-Warning (T "Windows build ${build}: hace falta Windows 10 2004 (19041) o superior; puede no arrancar." "Windows build ${build}: Windows 10 2004 (19041) or newer is required; it may not start.") }
        elseif ($build -lt 22000) { Write-Host (T "Windows 10 (build $build): se usa el D3D12Core.dll del paquete (necesario)." "Windows 10 (build $build): the package's D3D12Core.dll is used (needed).") }
    } catch { }
    try {
        $names = @(Get-CimInstance Win32_VideoController -ErrorAction Stop | ForEach-Object { $_.Name })
        if ($names.Count -gt 0) {
            if ($names -match 'AMD|Radeon') { }
            elseif ($names -match 'NVIDIA|GeForce|RTX') { Write-Warning (T 'GPU NVIDIA detectada: el camino NVIDIA es experimental (AMD Radeon es el probado).' 'NVIDIA GPU found: the NVIDIA path is experimental (AMD Radeon is the tested one).') }
            else { Write-Warning (T "GPU no probada: $($names -join ', '). Se necesita una GPU con Direct3D 12 (shader model 6.6) y driver reciente." "Untested GPU: $($names -join ', '). A Direct3D 12 GPU (shader model 6.6) with a recent driver is required.") }
        }
    } catch { }
}

# 2) The program and its own files.
if (-not (Test-Present (Join-Path $Root 'victory-amd.exe'))) {
    $problems.Add((T "No se encuentra victory-amd.exe en $Root. Descomprime el ZIP completo." "victory-amd.exe is not in $Root. Extract the whole ZIP."))
}
$fetchedAny = $false
foreach ($rel in $pins.Keys) {
    $path = Join-Path $Root $rel
    $bad = -not (Test-Present $path)
    if (-not $bad -and (Get-Sha256 $path) -ne $pins[$rel]) {
        # A file that is there but not the pinned one is left alone (a newer SDK may be wanted on purpose) - only said.
        Write-Host (T "Aviso: $rel no es el archivo fijado de V2.4 (se usa tal cual)." "Note: $rel is not the pinned V2.4 file (used as it is).")
    }
    if ($bad) {
        if ($NoDownload) { $problems.Add((T "Falta $rel (descarga automatica desactivada)." "$rel is missing (automatic download is off).")); continue }
        Write-Host (T "Falta ${rel}: descargando del sitio oficial y comprobando su SHA-256..." "${rel} is missing: downloading it from its maker and checking its SHA-256...")
        try { Install-Dep $rel; $fetchedAny = $true; Write-Host (T "  $rel instalado." "  $rel installed.") }
        catch { $problems.Add((T "No se pudo obtener $rel ($($_.Exception.Message)). Reintenta con internet, o descomprime de nuevo el ZIP completo." "Could not get $rel ($($_.Exception.Message)). Try again online, or extract the whole ZIP again.")) }
    }
}

# 3) Visual C++ runtime: beside the program or in Windows (never installed here: needs admin rights).
$vc = 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'
$vcMissing = @($vc | Where-Object { -not (Test-Path -LiteralPath (Join-Path $Root $_)) -and -not (Test-Path -LiteralPath (Join-Path $env:SystemRoot "System32\$_")) })
if ($vcMissing.Count -gt 0) {
    $problems.Add((T ("Falta el Visual C++ Redistributable x64 ($($vcMissing -join ', ')). Instalalo con: winget install --id Microsoft.VCRedist.2015+.x64  (o https://aka.ms/vs/17/release/vc_redist.x64.exe) y vuelve a abrir.") ("The x64 Visual C++ Redistributable is missing ($($vcMissing -join ', ')). Install it with: winget install --id Microsoft.VCRedist.2015+.x64  (or https://aka.ms/vs/17/release/vc_redist.x64.exe) and open this again.")))
}

if ($problems.Count -gt 0) {
    foreach ($p in $problems) { Write-Host "ERROR: $p" -ForegroundColor Red }
    exit 1
}
if ($fetchedAny) { Write-Host (T 'Dependencias completas.' 'Dependencies complete.') }
exit 0
