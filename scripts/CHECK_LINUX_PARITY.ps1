# VIctory Bogdy: the Linux start scripts (linux\) are a port of ENV_AMD.ps1, PLAY_AMD.ps1 and PREPARE_AMD.ps1.
# This check keeps the two from drifting apart. Runs on Windows with PowerShell 7 and Git Bash:
#  1. Behaviour: the real PLAY_AMD.ps1 / PREPARE_AMD.ps1 (nothing is started) and linux\env_amd.sh get the same
#     simulated PCs, variables and settings files; the BOGDY_/VICTORY_ environment, the engine's arguments and
#     the written settings.ini must be equal.
#  2. Names: every BOGDY_/VICTORY_ variable and launcher key of the Windows scripts is in linux\, or listed
#     below as Windows-only with its reason.
#  3. Fingerprint: the code lines of the Windows scripts, as of the last port (linux\windows-scripts.sha256).
#     After changing them: port the change to linux\, then run this with -Update.
# Not checked: anything under Wine or Proton (hardware detection, paths, the runner).
[CmdletBinding()]
param([switch]$Update, [string]$Child)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($Child) {
    # One simulated Windows start, in a process of its own (DOTNET_PROCESSOR_COUNT).
    $spec = Get-Content -LiteralPath $Child -Raw | ConvertFrom-Json
    foreach ($item in @(Get-ChildItem env:BOGDY_*, env:VICTORY_* -ErrorAction SilentlyContinue)) { Remove-Item "env:$($item.Name)" }
    foreach ($p in $spec.env.PSObject.Properties) { Set-Item "env:$($p.Name)" $p.Value }
    $global:spec = $spec
    $global:captured = $null
    function Get-CimInstance {
        [CmdletBinding()] param([Parameter(Position = 0)][string]$ClassName)
        if ($ClassName -eq 'Win32_ComputerSystem') { return [pscustomobject]@{ TotalPhysicalMemory = [long]$global:spec.ram } }
        foreach ($gpu in $global:spec.gpus.Split(';')) {
            $id, $name = $gpu.Split('|', 2)
            [pscustomobject]@{ PNPDeviceID = "PCI\VEN_$($id.ToUpperInvariant())&DEV_0000"; Name = $name; CurrentVerticalResolution = [int]$global:spec.height }
        }
    }
    function Get-ItemPropertyValue { [CmdletBinding()] param($LiteralPath, $Name) [long]$global:spec.vram }
    function Get-Process { [CmdletBinding()] param([Parameter(Position = 0)]$Name) }
    function Start-Process {
        [CmdletBinding()] param($FilePath, $ArgumentList, $WorkingDirectory, [switch]$NoNewWindow, [switch]$PassThru, $RedirectStandardOutput, $RedirectStandardError)
        Set-Content -LiteralPath $RedirectStandardOutput -Value 'simulated'
        $seen = [ordered]@{}
        foreach ($item in @(Get-ChildItem env:BOGDY_*, env:VICTORY_* -ErrorAction SilentlyContinue)) { $seen[$item.Name] = $item.Value }
        $global:captured = @{ env = $seen; args = @($ArgumentList | ForEach-Object { "$_".Trim('"') }) }
        $p = [pscustomobject]@{ Handle = 0; ExitCode = 0 }
        $p | Add-Member -MemberType ScriptMethod -Name WaitForExit -Value { } -PassThru
    }
    $script = Join-Path $spec.root "scripts\$(if ($spec.mode -eq 'play') { 'PLAY_AMD.ps1' } else { 'PREPARE_AMD.ps1' })"
    $arguments = @{ Executable = (Join-Path $spec.root 'victory-amd.exe'); GameDirectory = $spec.game; CacheDirectory = $spec.cache
        LogDirectory = $spec.logs; DataDirectory = $spec.data }
    # The launcher passes its texture profile to PLAY_AMD.ps1 as an argument too.
    if ($spec.mode -eq 'play' -and $spec.env.PSObject.Properties['VICTORY_TEXTURE_PROFILE']) { $arguments.TextureProfile = $spec.env.VICTORY_TEXTURE_PROFILE }
    & $script @arguments
    if (!$global:captured) { throw 'the script did not reach the engine start' }
    Write-Output "@@PARITY@@$($global:captured | ConvertTo-Json -Compress -Depth 4)"
    exit 0
}

$root = Split-Path -Parent $PSScriptRoot
$linux = Join-Path $root 'linux'
$problems = [System.Collections.Generic.List[string]]::new()
$windows = 'ENV_AMD.ps1', 'PLAY_AMD.ps1', 'PREPARE_AMD.ps1', 'START_PACKAGE.cmd'

function Get-CodeText([string]$Name) {
    $comment = if ($Name -like '*.cmd') { '^\s*rem\b' } else { '^\s*#' }
    (@(Get-Content -LiteralPath (Join-Path $PSScriptRoot $Name)) | Where-Object { $_.Trim() -and $_ -notmatch $comment } |
        ForEach-Object { $_.TrimEnd() }) -join "`n"
}

# 3. Fingerprint.
$record = Join-Path $linux 'windows-scripts.sha256'
$now = @(foreach ($name in $windows) {
    $bytes = [Text.Encoding]::UTF8.GetBytes((Get-CodeText $name))
    "$([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes)).ToLowerInvariant())  $name"
})
if ($Update) { [IO.File]::WriteAllText($record, (($now -join "`n") + "`n")) }
elseif (!(Test-Path -LiteralPath $record)) { $problems.Add('linux\windows-scripts.sha256 is missing: run with -Update') }
else {
    $old = @(Get-Content -LiteralPath $record)
    foreach ($line in $now) {
        if ($line -notin $old) { $problems.Add("$(($line -split '\s+')[1]) changed since the Linux port: port it to linux\, then run CHECK_LINUX_PARITY.ps1 -Update") }
    }
}

# 2. Names.
$windowsOnly = @{
    'BOGDY_D3D12_DRED'            = 'device-removed data: vkd3d-proton has only stubs'
    'BOGDY_LOG'                   = 'PLAY_AMD -TextureLevelsLog / -MemoryLog: set by hand'
    'BOGDY_DENORMALS'             = 'PLAY_AMD -FlushDenormals: set BOGDY_DENORMALS by hand'
    'BOGDY_ARENA_KEEP'            = 'PLAY_AMD -Experiment: set by hand'
    'BOGDY_NO_SPEED_DROP'         = 'PLAY_AMD -Experiment: set by hand'
}
$shell = (Get-ChildItem -LiteralPath $linux -Filter *.sh | ForEach-Object { Get-Content -LiteralPath $_.FullName -Raw }) -join "`n"
$codeText = ($windows | ForEach-Object { Get-CodeText $_ }) -join "`n"
foreach ($name in ([regex]::Matches($codeText, '(?<![A-Za-z])(BOGDY|VICTORY)_[A-Z0-9_]*[A-Z0-9]') | ForEach-Object Value | Sort-Object -Unique)) {
    if ($shell -notmatch "\b$name\b" -and !$windowsOnly.ContainsKey($name)) { $problems.Add("$name is in the Windows scripts and not in linux\") }
}
$envText = Get-CodeText 'ENV_AMD.ps1'
$keys = @(
    foreach ($m in [regex]::Matches($envText, '\$k -in @\(([^)]*)\)')) { foreach ($q in [regex]::Matches($m.Groups[1].Value, "'([A-Z0-9_]+)'")) { $q.Groups[1].Value } }
    foreach ($m in [regex]::Matches($envText, "\`$k -eq '([A-Z0-9_]+)'")) { $m.Groups[1].Value }
) | Sort-Object -Unique
if (!$keys) { throw 'Cannot parse the launcher keys' }
$portText = Get-Content -LiteralPath (Join-Path $linux 'env_amd.sh') -Raw
foreach ($k in $keys) { if ($portText -notmatch "(?m)^\s*([A-Z0-9_]+\|)*$k(\|[A-Z0-9_]+)*\)") { $problems.Add("launcher key $k has no case in linux\env_amd.sh") } }

# 1. Behaviour.
$git = (Get-Command git -ErrorAction Stop).Source
$bash = @((Join-Path (Split-Path (Split-Path $git)) 'bin\bash.exe'), (Join-Path (Split-Path (Split-Path (Split-Path $git))) 'bin\bash.exe'),
    "$env:ProgramFiles\Git\bin\bash.exe") | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (!$bash) { throw 'Git Bash not found (bin\bash.exe of Git for Windows)' }
$pwsh = (Get-Process -Id $PID).Path

$gb = 1GB
$xt = '1002|AMD Radeon RX 9060 XT'
$saved = "[video]`r`nresolution = 1920x1080`r`nanisotropy = default`r`ntex_lod_scale_global = default`r`nhost_ray_tracing = off`r`npicture_mode = series-s`r`nultrawide = On`r`n"
$picked = "resolution = 3440x1440`nresolution_picked = 1080p-to-1440p`nanisotropy = 8x`npicture_mode = series-x`n"
$allKeys = 'XESS_FG=1;FRAME_GENERATOR=fsr;HDR=0;RT=hardware;UPSCALER_SCALE=quality;FRAME_GENERATION=2x;GPU_VENDOR=AMD;MFG_UNLOCKER=1;' +
    'VEHICLE_AUTO_CENTER=OFF;REVERB_BYPASS=1;ULTRAWIDE=on;STREAM_BUDGET_MB=3000;CARD_BUDGET_MB=9000;VRAM_TARGET_PCT=80;AMD_VRAM_PCT=75;' +
    'KEPT_MIPS_MB=1500;DSTORAGE_WORKERS=6;INFLATE_CACHE_MB=512;VRAM_GUARD=0;RT=bad value;UNKNOWN=1;noequals'
$scenarios = @(
    @{ name = 'first run, 16 GB Radeon'; gpus = $xt; vram = 16 * $gb; ram = 32 * $gb; cpus = 12; height = 1440 }
    @{ name = 'first run, 8 GB, 1080p'; gpus = '1002|AMD Radeon RX 7600'; vram = 8 * $gb; ram = 16 * $gb; cpus = 16; height = 1080 }
    @{ name = 'first run, 6 GB RDNA 1'; gpus = '1002|AMD Radeon RX 5600 XT'; vram = 6 * $gb; ram = 8 * $gb; cpus = 8; height = 1080 }
    @{ name = 'saved settings, 12 GB'; gpus = '1002|AMD Radeon RX 6700 XT'; vram = 12 * $gb; ram = 16 * $gb; cpus = 16; height = 1440; ini = $saved }
    @{ name = 'GeForce beside a Ryzen'; gpus = '1002|AMD Radeon(TM) Graphics;10de|NVIDIA GeForce RTX 4070'; vram = 12 * $gb; ram = 32 * $gb; cpus = 16; height = 2160 }
    @{ name = 'other card'; gpus = '8086|Intel(R) Arc(TM) A770'; vram = 16 * $gb; ram = 16 * $gb; cpus = 12; height = 1440 }
    @{ name = 'every launcher key'; gpus = $xt; vram = 16 * $gb; ram = 64 * $gb; cpus = 16; height = 1440; dlss = $true
        env = @{ VICTORY_LAUNCHER_SWITCHES = $allKeys; VICTORY_TEXTURE_ROOM_PERCENT = '97'; VICTORY_TEXTURE_PROFILE = 'max-distance'
            BOGDY_HOST_MAX_WAVE = '64'; BOGDY_NOT_A_SWITCH = '1'; BOGDY_LOG = 'info'; BOGDY_CACHE_DIR = 'C:/elsewhere' } }
    @{ name = 'picked size, switches off'; gpus = $xt; vram = 8 * $gb; ram = 32 * $gb; cpus = 12; height = 1440; ini = $picked
        env = @{ VICTORY_PICTURE_MODE = '1080p-to-1440p'; VICTORY_VRAM_SAVING = '0'; VICTORY_PREFETCH = '0'; VICTORY_STREAM_BUDGET_MB = '0'
            VICTORY_KEEP_SETTINGS = '1'; VICTORY_CARD_BUDGET_MB = '7000'; VICTORY_TEXTURE_ROOM_PERCENT = '80' } }
    @{ name = 'ray tracing off, RDNA 2'; gpus = '1002|AMD Radeon RX 6600'; vram = 8 * $gb; ram = 16 * $gb; cpus = 12; height = 1080
        env = @{ BOGDY_RT = 'off'; VICTORY_PICTURE_MODE = 'series-s'; VICTORY_TEXTURE_PROFILE = 'detail' } }
    @{ name = 'ray tracing truly off'; gpus = '1002|AMD Radeon RX 6600'; vram = 8 * $gb; ram = 16 * $gb; cpus = 12; height = 1080
        env = @{ BOGDY_RT = 'off'; VICTORY_RT_TRUE_OFF = '1'; BOGDY_RESOLUTION = '1280x720'; BOGDY_ULTRAWIDE = 'off' } }
    @{ name = 'launcher ray tracing on over F10 off'; gpus = $xt; vram = 16 * $gb; ram = 16 * $gb; cpus = 12; height = 1440
        ini = "ray_tracing = Off`r`nresolution = 1920x1080`r`n"
        env = @{ VICTORY_LAUNCHER_SWITCHES = 'RT=hardware;RESOLUTION=1280x720'; VICTORY_F10_START = 'upscaler=fsr' } }
    @{ name = 'launcher ray tracing, F10 key given'; gpus = $xt; vram = 16 * $gb; ram = 16 * $gb; cpus = 12; height = 1440
        ini = "ray_tracing = off`n"
        env = @{ VICTORY_LAUNCHER_SWITCHES = 'RT=hardware;RESOLUTION=bad'; VICTORY_F10_START = '!ray_tracing=low;x=1' } }
    @{ name = 'launcher RT off, resolution kept'; gpus = $xt; vram = 16 * $gb; ram = 16 * $gb; cpus = 12; height = 1440
        ini = "ray_tracing = off`n"
        env = @{ VICTORY_LAUNCHER_SWITCHES = 'RT=hardware;RT=off;RESOLUTION=3440x1440'; BOGDY_RESOLUTION = '1600x900' } }
    @{ name = 'GeForce by choice'; gpus = "$xt;10de|NVIDIA GeForce RTX 3060"; vram = 12 * $gb; ram = 16 * $gb; cpus = 8; height = 1440
        env = @{ BOGDY_GPU_VENDOR = 'nvidia'; VICTORY_LAUNCHER_SWITCHES = 'REVERB_BYPASS=1' } }
)

function Format-Value([string]$Name, [string]$Value) {
    if ($Name -match '_(DIR|PATH)$') { return $Value.Replace('\', '/') }
    $Value
}

$temp = Join-Path ([IO.Path]::GetTempPath()) "victory-parity-$PID-$([guid]::NewGuid().ToString('N').Substring(0,8))"
$before = @{}
foreach ($item in @(Get-ChildItem env:BOGDY_*, env:VICTORY_*, env:PARITY_*, env:DOTNET_PROCESSOR_COUNT -ErrorAction SilentlyContinue)) { $before[$item.Name] = $item.Value }
function Clear-CheckEnvironment { foreach ($item in @(Get-ChildItem env:BOGDY_*, env:VICTORY_*, env:PARITY_* -ErrorAction SilentlyContinue)) { Remove-Item "env:$($item.Name)" } }
try {
    $n = 0
    foreach ($s in $scenarios) {
        $n++
        foreach ($mode in 'play', 'prepare') {
            $dir = Join-Path $temp "$n-$mode"
            $release = Join-Path $dir 'root'
            New-Item -ItemType Directory -Force (Join-Path $release 'scripts'), (Join-Path $release 'fsr'), (Join-Path $dir 'game'), (Join-Path $dir 'logs') | Out-Null
            if ($s.ContainsKey('dlss')) { New-Item -ItemType Directory -Force (Join-Path $release 'dlss') | Out-Null }
            foreach ($name in 'ENV_AMD.ps1', 'PLAY_AMD.ps1', 'PREPARE_AMD.ps1', 'engine-switches.txt', 'default-settings.ini') {
                Copy-Item -LiteralPath (Join-Path $PSScriptRoot $name) -Destination (Join-Path $release 'scripts')
            }
            New-Item -ItemType File (Join-Path $release 'victory-amd.exe'), (Join-Path $dir 'game\game_scarlett_master.exe') | Out-Null
            foreach ($side in 'win', 'sh') {
                New-Item -ItemType Directory -Force (Join-Path $dir "data-$side") | Out-Null
                if ($s.ContainsKey('ini')) {
                    New-Item -ItemType Directory -Force (Join-Path $dir "data-$side\7952987A") | Out-Null
                    [IO.File]::WriteAllText((Join-Path $dir "data-$side\7952987A\settings.ini"), $s.ini)
                }
            }
            $vars = if ($s.ContainsKey('env')) { $s.env } else { @{} }
            $fwd = { param($p) $p.Replace('\', '/') }
            $spec = @{ mode = $mode; root = $release; game = (Join-Path $dir 'game'); cache = (Join-Path $dir 'cache'); data = (Join-Path $dir 'data-win')
                logs = (Join-Path $dir 'logs'); gpus = $s.gpus; vram = [long]$s.vram; ram = [long]$s.ram; height = $s.height; env = $vars }
            $specFile = Join-Path $dir 'spec.json'
            $spec | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $specFile -Encoding utf8

            Clear-CheckEnvironment
            $env:DOTNET_PROCESSOR_COUNT = "$($s.cpus)"
            $out = & $pwsh -NoProfile -File $PSCommandPath -Child $specFile 2>&1
            $line = @($out | ForEach-Object { "$_" } | Where-Object { $_.StartsWith('@@PARITY@@') }) | Select-Object -Last 1
            if (!$line) { throw "$($s.name) ($mode): the Windows side failed:`n$($out -join "`n")" }
            $win = $line.Substring(10) | ConvertFrom-Json

            Clear-CheckEnvironment
            foreach ($k in $vars.Keys) { Set-Item "env:$k" $vars[$k] }
            $env:PARITY_GPUS = $s.gpus; $env:PARITY_VRAM = "$([long]$s.vram)"; $env:PARITY_RAM = "$([long]$s.ram)"
            $env:PARITY_CPUS = "$($s.cpus)"; $env:PARITY_HEIGHT = "$($s.height)"
            $out = & $bash (& $fwd (Join-Path $linux 'tests\parity_dump.sh')) $mode (& $fwd $release) (& $fwd $spec.cache) `
                (& $fwd (Join-Path $dir 'data-sh')) (& $fwd $spec.game) 2>&1
            if ($LASTEXITCODE -ne 0) { throw "$($s.name) ($mode): the Linux side failed:`n$($out -join "`n")" }
            Clear-CheckEnvironment

            $sh = @{}; $shArgs = @()
            foreach ($l in $out | ForEach-Object { "$_" }) {
                if ($l.StartsWith('@E ')) { $k, $v = $l.Substring(3).Split('=', 2); $sh[$k] = Format-Value $k $v }
                elseif ($l.StartsWith('@A ')) { $shArgs += $l.Substring(3) }
            }
            $expected = @{}
            foreach ($p in $win.env.PSObject.Properties) { $expected[$p.Name] = Format-Value $p.Name ($p.Value.Replace('data-win', 'data-sh')) }
            foreach ($k in @($expected.Keys) + @($sh.Keys) | Sort-Object -Unique) {
                $a = if ($expected.ContainsKey($k)) { $expected[$k] } else { '(unset)' }
                $b = if ($sh.ContainsKey($k)) { $sh[$k] } else { '(unset)' }
                if ($a -cne $b) { $problems.Add("$($s.name) ($mode): $k Windows '$a', Linux '$b'") }
            }
            # The Linux side gets forward-slash paths; the title's path is compared the same way.
            $a = (@($win.args) | ForEach-Object { "$_".Replace('\', '/') }) -join ' '
            $b = ($shArgs | ForEach-Object { "$_".Replace('\', '/') }) -join ' '
            if ($a -cne $b) { $problems.Add("$($s.name) ($mode): arguments Windows '$a', Linux '$b'") }
            foreach ($file in '7952987A\settings.ini', '7952987A\victory-tested-settings-v23', '7952987A\settings.ini.bak-v23') {
                $w = Join-Path $dir "data-win\$file"; $l = Join-Path $dir "data-sh\$file"
                $wh = if (Test-Path -LiteralPath $w) { (Get-FileHash -LiteralPath $w).Hash } else { '(none)' }
                $lh = if (Test-Path -LiteralPath $l) { (Get-FileHash -LiteralPath $l).Hash } else { '(none)' }
                if ($wh -ne $lh) { $problems.Add("$($s.name) ($mode): $file differs") }
            }
        }
    }
}
finally {
    Clear-CheckEnvironment
    Remove-Item env:DOTNET_PROCESSOR_COUNT -ErrorAction SilentlyContinue
    foreach ($k in $before.Keys) { Set-Item "env:$k" $before[$k] }
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Recurse -Force }
}

if ($problems.Count) { $problems | ForEach-Object { Write-Output "DRIFT  $_" }; exit 1 }
Write-Output "linux parity: $($scenarios.Count) simulated PCs (play and prepare), $($keys.Count) launcher keys: the same as Windows"
