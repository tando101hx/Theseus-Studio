[CmdletBinding()]
# VIctory Bogdy V2.4: starts victory-amd.exe (the engine with VIctory Bogdy's AMD layer) for the
# AMD launcher and by hand. It takes the launcher's arguments of the earlier betas; those that belonged
# to the old engine are accepted and have no effect here (the F1 menu in the game holds the picture
# options now, in its own settings file beside the saves).
param([string]$GameDirectory, [string]$Executable, [string]$LogDirectory,
    # Test runs: other data (saves, settings) and cache folders than the player's own.
    [string]$DataDirectory, [string]$CacheDirectory,
    [ValidateSet('series-x','series-s')][string]$Console='series-x',
    [switch]$SkipPreparation,
    [ValidateSet('baseline','portable')][string]$PerformanceProfile='portable',
    [switch]$FsrUpscale, [switch]$FsrFrameGeneration, [switch]$FrameGenerationStartOff, [switch]$FsrFallback,
    [ValidateRange(50,97)][Nullable[int]]$TextureRoomPercent,
    [ValidateRange(0,8192)][Nullable[int]]$TextureTargetReserveMB,
    [ValidateSet('default','1080p-to-1440p','native-1440p','1080p-fsr')][string]$Picture='default',
    [switch]$NoConsole, [switch]$Intro,
    [switch]$KeepUploadArenas,
    [switch]$PrecreateMipTextures,
    [switch]$DeduplicateMipUploads,
    [switch]$BatchMipBarriers,
    [switch]$IndexMipUploads,
    [switch]$YieldReadyThreads,
    [switch]$FlushDenormals,
    [switch]$TextureLevelsLog,
    [switch]$MemoryLog,
    [ValidateSet('default','detail','detail-and-streaming','max-distance','model-distance','model-distance-max','far-levels','far-levels-max','far-textures-only','model-distance-only')][string]$TextureProfile='default',
    # Comparison runs only. (No comments inside this ValidateSet: the AMD launcher reads its names from the text.)
    [ValidateSet('none','wave64','threads-default','feed-unlocked','pager-backoff','detile-bands','arena-keep','cpu-pack','reverb-bypass','mip-bias-auto','tree-lod','skyline-lod','no-speed-drop')][string]$Experiment='none'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path $PSScriptRoot -Parent
if ([string]::IsNullOrWhiteSpace($Executable)) { $Executable = Join-Path $root 'victory-amd.exe' }
if (!(Test-Path -LiteralPath $Executable -PathType Leaf)) { throw "victory-amd.exe not found: $Executable" }
# V2.1: the program's own files (fsr\, D3D12\D3D12Core.dll, SDL3.dll) and the Visual C++ runtime: fetched from their makers
# when missing (pinned SHA-256), or said clearly. VICTORY_NO_AUTO_DEPS=1 only reports.
$depsCheck = Join-Path $PSScriptRoot 'CHECK_DEPS_AMD.ps1'
if (Test-Path -LiteralPath $depsCheck -PathType Leaf) {
    & $depsCheck -Root $root
    if ($LASTEXITCODE -ne 0) { throw 'Missing files / Faltan archivos: see the messages above / mira los mensajes de arriba.' }
}
if ([string]::IsNullOrWhiteSpace($GameDirectory)) { $GameDirectory = $env:VICTORY_GAME_DIR }
if ([string]::IsNullOrWhiteSpace($GameDirectory)) {
    # The folder the launcher already knows (its wizard saved it), so a direct start does not ask again.
    $launcherConfig = Join-Path $env:LOCALAPPDATA 'VIctoryBogdy\launcher\config.json'
    if (Test-Path -LiteralPath $launcherConfig -PathType Leaf) {
        try { $saved = (Get-Content -LiteralPath $launcherConfig -Raw | ConvertFrom-Json).game_dir } catch { $saved = $null }
        if ($saved -and (Test-Path -LiteralPath (Join-Path $saved 'game_scarlett_master.exe') -PathType Leaf)) { $GameDirectory = $saved }
    }
}
if ([string]::IsNullOrWhiteSpace($GameDirectory)) { $GameDirectory = Read-Host 'Folder containing your authorized local game installation' }
$title = Join-Path (Get-Item -LiteralPath $GameDirectory -ErrorAction Stop).FullName 'game_scarlett_master.exe'
if (!(Test-Path -LiteralPath $title -PathType Leaf)) { throw "game_scarlett_master.exe is not in $GameDirectory" }
foreach ($running in 'victory-amd','game_scarlett_master') {
    if (Get-Process $running -ErrorAction SilentlyContinue) { throw 'The game is already running.' }
}

$home_ = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'VIctoryBogdy'
if ([string]::IsNullOrWhiteSpace($LogDirectory)) { $LogDirectory = Join-Path $home_ 'amd-preload-v1\logs' }
# Without -CacheDirectory (the .cmd files), the folder chosen in the launcher.
if ([string]::IsNullOrWhiteSpace($CacheDirectory)) {
    $note = Join-Path $home_ 'launcher-cache-dir.txt'
    if (Test-Path -LiteralPath $note) {
        $chosen = (Get-Content -LiteralPath $note -Raw).Trim()
        if ($chosen -and (Split-Path $chosen -Leaf) -eq 'bogdy-cache' -and (Test-Path -LiteralPath (Split-Path $chosen -Parent))) { $CacheDirectory = $chosen }
    }
}
$cache = if ([string]::IsNullOrWhiteSpace($CacheDirectory)) { Join-Path $home_ 'bogdy-cache' } else { $CacheDirectory }
# The saves and the F1 menu's settings file: the same data folder as the earlier betas (the launcher's
# save manager works on it).
$data = if ([string]::IsNullOrWhiteSpace($DataDirectory)) { Join-Path $home_ 'data' } else { $DataDirectory }
New-Item -ItemType Directory -Force $LogDirectory, $cache, $data | Out-Null

# The engine environment, the same as PREPARE_AMD.ps1 sets (ENV_AMD.ps1): the switches that shape the
# pipelines are part of the warm manifest's identity, so the first start reuses what PREPARE made.
# The caller's BOGDY_* that the engine reads are kept (issue #170); AMD-only values only on an AMD card.
. (Join-Path $PSScriptRoot 'ENV_AMD.ps1')
$vendor = Set-BogdyEngineEnvironment -Root $root -Cache $cache -Data $data -GameDirectory (Split-Path -Parent $title) -TextureRoomPercent $TextureRoomPercent -TextureProfile $TextureProfile
# Test switches of the earlier engine that this one does not read (CHECK_SWITCHES.ps1 checks every BOGDY_
# this script sets): accepted so the launcher's arguments keep working, and said to have no effect.
$noEffect = [System.Collections.Generic.List[string]]::new()
if ($TextureProfile -ne 'default') {
    # The mip bias of the test profiles is set by ENV_AMD.ps1 (the same for PREPARE).
    if ($TextureProfile -ne 'detail') { $noEffect.Add("-TextureProfile $TextureProfile (distances, upload dedup)") }
}
# The launcher's VRAM reserve: V2.1 took it and set nothing either; the engine sizes its own free reserve
# (a sixteenth of the budget, 256 MB to 1 GB). The texture room is the target (ENV_AMD.ps1).
if ($null -ne $TextureTargetReserveMB) { $noEffect.Add("-TextureTargetReserveMB $TextureTargetReserveMB (the engine sizes its own reserve)") }
foreach ($s in @(@($BatchMipBarriers, '-BatchMipBarriers'), @($IndexMipUploads, '-IndexMipUploads'), @($DeduplicateMipUploads, '-DeduplicateMipUploads'),
        @($KeepUploadArenas, '-KeepUploadArenas'), @($PrecreateMipTextures, '-PrecreateMipTextures'), @($YieldReadyThreads, '-YieldReadyThreads'))) {
    if ($s[0]) { $noEffect.Add($s[1]) }
}

# Diagnostics build only: log, every report, the bound texture views drawn coarser than the title asks.
if ($TextureLevelsLog) {
    $env:BOGDY_LOG = 'info,bogdy_gpu::texlevels=debug'
    Write-Host 'Texture diagnostics: texture levels lines in the log'
}

# Measuring run: the layer's memory line every 30 s.
if ($MemoryLog) {
    $env:BOGDY_LOG = if ($env:BOGDY_LOG) { "$env:BOGDY_LOG,bogdy_gpu::hostmem=debug" } else { 'info,bogdy_gpu::hostmem=debug' }
    Write-Host 'Memory diagnostics: memory line in the log'
}

# V2.1 (GPU hangs #127/#138/#123: no report named the command, DRED was off): after a start that ended in
# a GPU hang, the next start turns on device-removed data (DRED) once, so the log names the command.
$dredMarker = Join-Path $LogDirectory 'gpu-hang-dred-next.txt'
if (Test-Path -LiteralPath $dredMarker -PathType Leaf) {
    $env:BOGDY_D3D12_DRED = '1'
    Write-Host "The last start ended in a GPU hang ($((Get-Content -LiteralPath $dredMarker -TotalCount 1))): DRED on for this start"
    Remove-Item -LiteralPath $dredMarker -Force -ErrorAction SilentlyContinue
}
if ($FlushDenormals) {
    $env:BOGDY_DENORMALS = 'flush'
}

switch ($Experiment) {
    'reverb-bypass' { $env:BOGDY_REVERB_BYPASS = '1' }
    # V2.3: finer road and ground textures are not lowered while driving fast (A/B, not tried in game).
    'no-speed-drop' { $env:BOGDY_NO_SPEED_DROP = '1' }
    'wave64' { Remove-Item env:BOGDY_HOST_MAX_WAVE -ErrorAction SilentlyContinue }
    'threads-default' { Remove-Item env:BOGDY_PRELOAD_THREADS -ErrorAction SilentlyContinue }
    'arena-keep' { $env:BOGDY_ARENA_KEEP = '256' }
    'cpu-pack' { $env:BOGDY_ARENA_KEEP = '256'; $noEffect.Add('-Experiment cpu-pack (all but its arena keep)') }
    { $_ -in 'feed-unlocked','pager-backoff','detile-bands','mip-bias-auto','tree-lod','skyline-lod' } { $noEffect.Add("-Experiment $_") }
}
if ($noEffect.Count) { Write-Host "No effect in this engine: $($noEffect -join ', ')" }

# The F10 menu's console profile (picture_mode in the settings file beside the saves, or VICTORY_PICTURE_MODE)
# decides the console, as beta22's saved picture did; 'default' (custom) leaves -Console as given.
$pictureMode = $env:VICTORY_PICTURE_MODE
if ([string]::IsNullOrWhiteSpace($pictureMode)) {
    $settingsIni = Get-ChildItem -LiteralPath $data -Directory -ErrorAction SilentlyContinue |
        ForEach-Object { Join-Path $_.FullName 'settings.ini' } | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
        Sort-Object { (Get-Item -LiteralPath $_).LastWriteTime } -Descending | Select-Object -First 1
    if ($settingsIni) {
        $line = Select-String -LiteralPath $settingsIni -Pattern '^\s*picture_mode\s*=\s*([^;#\s]+)' | Select-Object -Last 1
        if ($line) { $pictureMode = $line.Matches[0].Groups[1].Value }
    }
}
$pictureConsole = switch -Regex ($pictureMode) {
    '^(series-s-fsr|series-s)$' { 'series-s' }
    '^(1080p-to-1440p|1080p-fsr|native-1440p|series-x)$' { 'series-x' }
    default { $null }
}
if ($pictureConsole -and $pictureConsole -ne $Console) {
    Write-Host "Picture mode $pictureMode (F10 menu): Xbox $(if ($pictureConsole -eq 'series-x') { 'Series X' } else { 'Series S' }) instead of -Console $Console."
    $Console = $pictureConsole
}

$log = Join-Path $LogDirectory ((Get-Date -Format yyyyMMdd-HHmmss-fff) + '-' + [guid]::NewGuid().ToString('N').Substring(0,8) + '-runtime.log')
$pictureNote = $(if ($Console -eq 'series-x') { 'series-x' } else { 'series-s' })
[ordered]@{ Engine = 'bogdy'; Console = $Console; Picture = $pictureNote; Experiment = $Experiment
    Notes = 'Private launch metadata. No FPS inferred.' } |
    ConvertTo-Json | Set-Content -LiteralPath ($log + '.launch.json') -Encoding utf8

# Streamed-memory budget sized to the card (v1.0.1: 6-8 GB cards ran out of card memory in the world,
# then the water readback stopped the game, 0xC0000409 WaterTarget). 8 GB or less: 2500 MB, 6 GB or
# less: 2000 MB; larger cards keep the title's own. VICTORY_STREAM_BUDGET_MB=<MB> sets it, =0 keeps
# the title's own on any card.
function Get-CardMemoryMB {
    $largest = 0L
    $class = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
    foreach ($key in (Get-ChildItem -LiteralPath $class -ErrorAction SilentlyContinue)) {
        $value = $null
        try { $value = Get-ItemPropertyValue -LiteralPath $key.PSPath -Name 'HardwareInformation.qwMemorySize' -ErrorAction Stop } catch { continue }
        if ($value -is [byte[]]) { $value = [BitConverter]::ToInt64($value, 0) }
        if ($value -and [int64]$value -gt $largest) { $largest = [int64]$value }
    }
    [int64]($largest / 1MB)
}
$streamBudget = $null
if ($env:VICTORY_STREAM_BUDGET_MB -match '^\s*\d+\s*$') {
    if ([int]$env:VICTORY_STREAM_BUDGET_MB -gt 0) { $streamBudget = [int]$env:VICTORY_STREAM_BUDGET_MB }
} elseif ($vendor -eq 'AMD') {
    $cardMB = Get-CardMemoryMB
    if ($cardMB -gt 0 -and $cardMB -le 6656) { $streamBudget = 2000 }
    elseif ($cardMB -gt 6656 -and $cardMB -le 8704) { $streamBudget = 2500 }
    if ($cardMB -gt 0) { Write-Host "Card memory: $cardMB MB; stream budget: $(if ($streamBudget) { "$streamBudget MB" } else { "the title's own" })" }
}
# VRAM saving (kept mips 1024 MB, target 88%) is set by ENV_AMD.ps1 on AMD cards.
# The launcher's texture room (-TextureRoomPercent) is set by ENV_AMD.ps1, the same for PREPARE.
# V2.3 (pop-in; game files and decoded cache on a SATA SSD): with 32 GB of RAM or more on AMD, the ranges
# the title reads are read ahead into Windows' file cache (the first run records them, later runs read
# ahead; stops under 4 GB free). VICTORY_PREFETCH=0 turns it off; BOGDY_DSTORAGE_PREFETCH_MB wins.
if ($vendor -eq 'AMD' -and "$env:VICTORY_PREFETCH" -notmatch '^\s*0\s*$' -and [string]::IsNullOrWhiteSpace($env:BOGDY_DSTORAGE_PREFETCH_MB)) {
    $ram = (Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction SilentlyContinue).TotalPhysicalMemory
    if ($ram -and [Math]::Round($ram / 1GB) -ge 32) {
        $env:BOGDY_DSTORAGE_PREFETCH_MB = '6144'
        Write-Host 'Read-ahead: 6144 MB of the game files into the file cache (VICTORY_PREFETCH=0: off)'
    }
}
# The card memory budget the layer goes by (VICTORY_CARD_BUDGET_MB, MB; lower than the system's only).
$cardBudget = $null
if ("$env:VICTORY_CARD_BUDGET_MB" -match '^\s*\d+\s*$' -and [int]$env:VICTORY_CARD_BUDGET_MB -ge 1024) {
    $cardBudget = [int]$env:VICTORY_CARD_BUDGET_MB
    Write-Host "Card budget: $cardBudget MB"
}
$arguments = @('run', "`"$title`"", '--execute', '--console', $Console)
if ($streamBudget) { $arguments += @('--stream-budget', "$streamBudget") }
if ($cardBudget) { $arguments += @('--card-budget', "$cardBudget") }
$arguments += '--'
if (!$Intro) { $arguments += '-skipToIIS' }
Write-Host "BY BOGDY 6 PC EDITION (V2.4): Xbox Series $(if ($Console -eq 'series-x') { 'X' } else { 'S' })"
Write-Host 'The first start makes every pipeline before the game takes input: wait for the count at the top to finish.'
Write-Host "Log: $log"
$process = Start-Process -FilePath $Executable -ArgumentList $arguments -WorkingDirectory $root -NoNewWindow -PassThru `
    -RedirectStandardOutput ($log + '.stdout.log') -RedirectStandardError $log
$null = $process.Handle
$process.WaitForExit()
Write-Host "exit $($process.ExitCode)"
# The exit code beside the log (v1.0.1: a run ended with nothing logged). No file at all means
# this window was closed too (the console's close ends both). 1 with no crash: Task Manager or
# another TerminateProcess; 0xC000013A: Ctrl+C / console close; 0xC0000409: fail-fast.
$code = $process.ExitCode
try {
    [ordered]@{
        ExitCode = $code
        ExitCodeHex = ('0x{0:X8}' -f ($code -band 0xFFFFFFFFL))
        Ended = (Get-Date).ToUniversalTime().ToString('o')
    } | ConvertTo-Json | Set-Content -LiteralPath ($log + '.exit.json') -Encoding utf8
} catch { Write-Host "exit code not written: $_" }
# A GPU hang (device removed / DEVICE_HUNG, or the title's watchdog after no frame for 20 s): mark the next
# start for DRED (above). Not after a clean exit or a console close.
if ($code -ne 0 -and ($code -band 0xFFFFFFFFL) -ne 0xC000013AL -and (Test-Path -LiteralPath $log -PathType Leaf)) {
    try {
        $hang = Get-Content -LiteralPath $log -Tail 3000 | Select-String -Pattern 'host GPU device removed|DXGI_ERROR_DEVICE_HUNG|stall: no frame begun' | Select-Object -Last 1
        if ($hang) {
            "$(Split-Path -Leaf $log): $($hang.Line.Trim())" | Set-Content -LiteralPath $dredMarker -Encoding utf8
            Write-Host 'GPU hang found in the log: the next start turns on DRED to name the command.'
        }
    } catch { Write-Host "GPU hang check skipped: $_" }
}
exit $process.ExitCode
