# VIctory Bogdy V2.4: the engine environment that PLAY_AMD.ps1 and PREPARE_AMD.ps1 both set (dot-sourced by
# both). Every BOGDY_ variable outside the engine's RUNTIME_ONLY list (crates/bogdy-gpu/src/pipeline/manifest.rs)
# is part of the warm pipeline manifest's identity: when PREPARE and PLAY set different ones, the first start
# throws away what PREPARE made. So the switches that shape pipelines are set here, once, for both.
#
# - BOGDY_* the caller set (by hand or a test) that the engine reads (engine-switches.txt, generated from
#   crates/ by CHECK_SWITCHES.ps1 -Update) pass through; any other BOGDY_* is cleared.
# - The launcher's choices (VICTORY_LAUNCHER_SWITCHES="KEY=value;...") are applied, validated.
# - AMD-only values (32-lane waves, CPU set, VRAM saving) only when the card is AMD; NVIDIA and other cards
#   keep the engine's own defaults.
Set-StrictMode -Version Latest

# Set by the scripts themselves: a caller's value is not kept.
$script:BogdyOwnedSwitches = 'BOGDY_CACHE_DIR', 'BOGDY_DATA_DIR', 'BOGDY_GAME_DIR', 'BOGDY_FSR_PATH', 'BOGDY_DLSS_PATH'

function Get-BogdyEngineSwitch {
    <#
    .SYNOPSIS
        The BOGDY_ variable names the engine reads (scripts\engine-switches.txt, one per line).
    #>
    [CmdletBinding()]
    [OutputType([string[]])]
    param([Parameter(Mandatory)][string]$ScriptsDirectory)
    $list = Join-Path $ScriptsDirectory 'engine-switches.txt'
    if (!(Test-Path -LiteralPath $list -PathType Leaf)) { return [string[]]@() }
    [string[]](Get-Content -LiteralPath $list | Where-Object { $_ -match '^BOGDY_[A-Z0-9_]+$' })
}

function Get-BogdyGpuVendor {
    <#
    .SYNOPSIS
        AMD, NVIDIA, INTEL or OTHER: the launcher's choice (GPU_VENDOR, for hybrid laptops) or BOGDY_GPU_VENDOR
        when given, else NVIDIA for a GeForce without a Radeon card of its own, else INTEL for an Intel Arc
        without one, else AMD when an AMD display adapter is present, else OTHER.
    #>
    [CmdletBinding()]
    [OutputType([string])]
    param([string]$Requested)
    if ($Requested -match '^(AMD|NVIDIA)$') { return $Requested.ToUpperInvariant() }
    $cards = @()
    try { $cards = @(Get-CimInstance -ClassName Win32_VideoController -ErrorAction Stop) } catch { $cards = @() }
    $amd = @($cards | Where-Object { "$($_.PNPDeviceID)" -match 'VEN_1002' })
    $nvidia = @($cards | Where-Object { "$($_.PNPDeviceID)" -match 'VEN_10DE' })
    # A GeForce beside a Ryzen's own graphics ("AMD Radeon(TM) Graphics", "780M", "RX Vega 8 Graphics") is an
    # NVIDIA PC: AMD then only with a Radeon card of its own.
    $radeonCard = @($amd | Where-Object { "$($_.Name)" -match 'Radeon(\(TM\))? (RX|Pro|VII)' -and "$($_.Name)" -notmatch 'Vega \d+ Graphics' })
    if ($nvidia.Count -and -not $radeonCard.Count) { return 'NVIDIA' }
    # Intel Arc (experimental), also beside a Ryzen's own graphics: it takes none of the AMD settings.
    $arc = @($cards | Where-Object { "$($_.PNPDeviceID)" -match 'VEN_8086' -and "$($_.Name)" -match '\bArc\b' })
    if ($arc.Count -and -not $radeonCard.Count) { return 'INTEL' }
    if ($amd.Count) { return 'AMD' }
    'OTHER'
}

function Get-BogdyCardMemoryBytes {
    <#
    .SYNOPSIS
        The largest display adapter's own memory in bytes, from the registry; 0: unknown.
    #>
    [CmdletBinding()]
    [OutputType([long])]
    param()
    $bytes = 0L
    foreach ($key in (Get-ChildItem -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}' -ErrorAction SilentlyContinue)) {
        try {
            $value = Get-ItemPropertyValue -LiteralPath $key.PSPath -Name 'HardwareInformation.qwMemorySize' -ErrorAction Stop
            if ($value -is [byte[]]) { $value = [BitConverter]::ToInt64($value, 0) }
            $bytes = [Math]::Max($bytes, [int64]$value)
        } catch { continue }
    }
    $bytes
}

function Update-BogdyTestedSetting {
    <#
    .SYNOPSIS
        V2.3: once, gives a settings.ini from an earlier release the tested anisotropy and texture distance
        where it still says 'default'. A value the player chose stays; after this one time, 'default' stays too.
    .PARAMETER TitleData
        The folder of settings.ini.
    .PARAMETER CardMB
        The card's memory in MB (0: unknown). The texture distance is raised from 12 GB on only: it asks
        for more texture memory.
    #>
    [CmdletBinding()]
    [OutputType([void])]
    param([Parameter(Mandatory)][string]$TitleData, [long]$CardMB)
    $ini = Join-Path $TitleData 'settings.ini'
    $marker = Join-Path $TitleData 'victory-tested-settings-v23'
    if ("$env:VICTORY_KEEP_SETTINGS" -match '^\s*1\s*$' -or (Test-Path -LiteralPath $marker) -or
        !(Test-Path -LiteralPath $ini -PathType Leaf)) { return }
    $text = Get-Content -LiteralPath $ini -Raw -Encoding UTF8
    if ([string]::IsNullOrEmpty($text)) { return }
    $tested = [ordered]@{ anisotropy = '16x' }
    if ($CardMB -ge 11264) { $tested['tex_lod_scale_global'] = '1.5' }
    $changed = [System.Collections.Generic.List[string]]::new()
    $seen = 0
    foreach ($key in $tested.Keys) {
        if ($text -match "(?m)^[ \t]*$key[ \t]*=") { $seen++ }
        $pattern = "(?m)^([ \t]*$key[ \t]*=[ \t]*)default(?=[ \t]*\r?$)"
        if ($text -match $pattern) {
            $text = $text -replace $pattern, "`${1}$($tested[$key])"
            $changed.Add("$key = $($tested[$key])")
        }
    }
    if ($changed.Count) {
        Copy-Item -LiteralPath $ini -Destination "$ini.bak-v23" -Force
        Set-Content -LiteralPath $ini -Value $text -NoNewline -Encoding utf8NoBOM
        Write-Host "Tested settings filled in where 'default' was: $($changed -join ', ') (before: settings.ini.bak-v23; F10 changes them)"
    }
    # A file that lacks a key yet (the engine adds it) is looked at again next time.
    if ($seen -eq $tested.Count) { New-Item -ItemType File -Path $marker -Force | Out-Null }
}

function Get-BogdyPictureMode {
    <#
    .SYNOPSIS
        The console and output size of a picture mode (BOGDY-PICTURE-MODES: VICTORY_PICTURE_MODE, the
        launcher's choice, or settings.ini's picture_mode), as the engine's PICTURE_MODES; $null for
        'default' (custom) or an unknown name. Resolution $null: the title's own.
    #>
    [CmdletBinding()]
    [OutputType([hashtable])]
    param([string]$Name)
    switch -Regex ("$Name".Trim()) {
        '^(series-s-fsr|series-s)$' { return @{ Console = 'series-s'; Resolution = $null } }
        '^(1080p-to-1440p|1080p-fsr|native-1440p)$' { return @{ Console = 'series-x'; Resolution = '2560x1440' } }
        '^series-x$' { return @{ Console = 'series-x'; Resolution = $null } }
    }
    $null
}

function Get-BogdySavedSetting {
    <#
    .SYNOPSIS
        A value of the F10 menu's settings.ini (the newest under BOGDY_DATA_DIR); $null when it has none.
    #>
    [CmdletBinding()]
    [OutputType([string])]
    param([Parameter(Mandatory)][string]$Data, [Parameter(Mandatory)][string]$Key)
    $ini = Get-ChildItem -LiteralPath $Data -Directory -ErrorAction SilentlyContinue |
        ForEach-Object { Join-Path $_.FullName 'settings.ini' } | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
        Sort-Object { (Get-Item -LiteralPath $_).LastWriteTime } -Descending | Select-Object -First 1
    if (-not $ini) { return }
    $line = Select-String -LiteralPath $ini -Pattern "^\s*$([regex]::Escape($Key))\s*=\s*([^;#\s]+)" | Select-Object -Last 1
    if ($line) { $line.Matches[0].Groups[1].Value }
}

function Set-BogdyOutputSize {
    <#
    .SYNOPSIS
        This start's output size and ultrawide, every card, for PREPARE and PLAY alike.
    .DESCRIPTION
        BOGDY_RESOLUTION, first of: the caller's; a size picked by hand in the F10 menu while the launcher's
        picture mode was the current one; the picture mode's; the settings file's. VICTORY_RESOLUTION_SOURCE
        says 'picked' (the player's own) or 'default' (the template's or the picture mode's). The engine reads
        the size only from BOGDY_RESOLUTION, and it is part of the pipeline manifest identity.
        BOGDY_ULTRAWIDE (the launcher's On / Off, or the caller's) wins over VICTORY_ULTRAWIDE, the F10 value.
    #>
    [CmdletBinding()]
    param([Parameter(Mandatory)][string]$Data)
    if ([string]::IsNullOrWhiteSpace($env:BOGDY_ULTRAWIDE)) {
        $ultrawide = Get-BogdySavedSetting -Data $Data -Key 'ultrawide'
        $env:VICTORY_ULTRAWIDE = if ($ultrawide -match '^(on|off)$') { $ultrawide.ToLowerInvariant() } else { 'auto' }
    }
    if (-not [string]::IsNullOrWhiteSpace($env:BOGDY_RESOLUTION)) { return }
    $mode = Get-BogdyPictureMode -Name $env:VICTORY_PICTURE_MODE
    $saved = Get-BogdySavedSetting -Data $Data -Key 'resolution'
    if ($saved -notmatch '^\d{3,4}x\d{3,4}$') { $saved = $null }
    $note = Get-BogdySavedSetting -Data $Data -Key 'resolution_picked'
    $picked = $false
    if ($saved -and $note) {
        $current = if ($mode) { "$env:VICTORY_PICTURE_MODE".Trim() } else { 'f10' }
        $picked = $note -eq $current
    }
    elseif ($saved -and -not ($mode -and $mode.Resolution)) {
        # No note (a file from V2.3 or earlier): a size the scripts never write was picked by hand.
        $picked = $saved -ne '2560x1440'
        if ($saved -eq '1920x1080') {
            $height = 0
            try { $height = [int](Get-CimInstance Win32_VideoController -ErrorAction Stop | Measure-Object CurrentVerticalResolution -Maximum).Maximum } catch {}
            $picked = $height -gt 1080
        }
    }
    $size = if ($picked) { $saved } elseif ($mode) { $mode.Resolution } else { $saved }
    if (-not $size) { return }
    $env:BOGDY_RESOLUTION = $size
    $env:VICTORY_RESOLUTION_SOURCE = if ($picked) { 'picked' } else { 'default' }
    Write-Host "Output size $size ($(if ($picked) { 'picked in the F10 menu' } elseif ($mode) { 'picture mode' } else { 'settings file' }))."
}

function Test-BogdyOlderRadeon {
    <#
    .SYNOPSIS
        A Radeon older than RDNA 2 (RX 400/500/5000, Vega, R7/R9, HD), by its name. Unknown names: no.
    #>
    [CmdletBinding()]
    [OutputType([bool])]
    param([string]$Name)
    if ($Name -match 'RX\s*(6|7|9)\d{3}') { return $false }
    [bool]($Name -match 'RX\s*(5\d{3}|[45]\d{2})(?!\d)|RX Vega|Radeon\s*(\(TM\))?\s*(Pro\s+)?(RX\s+)?(VII|Vega)|R[79] \d{3}|Radeon HD')
}

function Set-BogdyEngineEnvironment {
    <#
    .SYNOPSIS
        Sets this start's BOGDY_ environment, the same for PLAY_AMD.ps1 and PREPARE_AMD.ps1.
    .PARAMETER Root
        The release folder (victory-amd.exe, fsr\, dlss\).
    .PARAMETER Cache
        BOGDY_CACHE_DIR.
    .PARAMETER Data
        BOGDY_DATA_DIR (saves and settings).
    .PARAMETER GameDirectory
        BOGDY_GAME_DIR, when known.
    .OUTPUTS
        The vendor the values were chosen for: AMD, NVIDIA or OTHER.
    #>
    [CmdletBinding()]
    [OutputType([string])]
    param(
        [Parameter(Mandatory)][string]$Root,
        [Parameter(Mandatory)][string]$Cache,
        [Parameter(Mandatory)][string]$Data,
        [string]$GameDirectory,
        # The launcher's texture room (50-97; 80 = unchanged) and texture profile. Both shape the pipeline
        # manifest identity (BOGDY_VRAM_TARGET_PCT, BOGDY_MIP_BIAS), so PLAY and PREPARE must pass the same.
        # Unset: VICTORY_TEXTURE_ROOM_PERCENT / VICTORY_TEXTURE_PROFILE from the launcher.
        [Nullable[int]]$TextureRoomPercent,
        [string]$TextureProfile
    )
    if ($null -eq $TextureRoomPercent -and "$env:VICTORY_TEXTURE_ROOM_PERCENT" -match '^\d{1,2}$') { $TextureRoomPercent = [int]$env:VICTORY_TEXTURE_ROOM_PERCENT }
    if ($null -ne $TextureRoomPercent -and ($TextureRoomPercent -lt 50 -or $TextureRoomPercent -gt 97)) { throw "TextureRoomPercent $TextureRoomPercent is outside 50-97" }
    if ([string]::IsNullOrWhiteSpace($TextureProfile)) { $TextureProfile = if ("$env:VICTORY_TEXTURE_PROFILE" -match '^[a-z-]{1,40}$') { $env:VICTORY_TEXTURE_PROFILE } else { 'default' } }
    # 1. The caller's own switches that the engine reads survive (issue #170); the rest is cleared.
    $engine = Get-BogdyEngineSwitch -ScriptsDirectory $PSScriptRoot
    $kept = @{}; $dropped = [System.Collections.Generic.List[string]]::new()
    foreach ($item in @(Get-ChildItem env:BOGDY_* -ErrorAction SilentlyContinue)) {
        $name = $item.Name.ToUpperInvariant()
        if ($name -in $engine -and $name -notin $script:BogdyOwnedSwitches -and "$($item.Value)" -match '^[\x20-\x7E]{1,260}$') { $kept[$name] = $item.Value }
        elseif ($name -notin $script:BogdyOwnedSwitches) { $dropped.Add($name) }
        Remove-Item "env:$($item.Name)"
    }
    if ($dropped.Count) { Write-Host "Not read by this engine, dropped: $($dropped -join ' ')" }
    foreach ($name in $kept.Keys) { Set-Item "env:$name" $kept[$name] }
    if ($kept.Count) { Write-Host "Your switches kept: $(($kept.Keys | Sort-Object | ForEach-Object { "$_=$($kept[$_])" }) -join ' ')" }

    # 2. The launcher's Play page choices (validated; the engine reads every key, CHECK_SWITCHES.ps1 checks it).
    # Its game menu options go apart, in VICTORY_F10_START ("key=value;..." of settings.ini): the engine takes
    # them for this start without fixing the F10 rows or writing the file.
    $rtAsked = $false
    if ($env:VICTORY_LAUNCHER_SWITCHES) {
        foreach ($kv in $env:VICTORY_LAUNCHER_SWITCHES.Split(';')) {
            $k, $v = $kv.Split('=', 2)
            if ($null -eq $v) { continue }
            if ($k -in @('XESS_FG', 'FRAME_GENERATOR', 'HDR') -and $v -match '^[A-Za-z0-9.]{1,8}$') { Set-Item "env:BOGDY_$k" $v }
            elseif ($k -eq 'RT' -and $v -cmatch '^(hardware|off)$') { $env:BOGDY_RT = $v; $rtAsked = $v -eq 'hardware' }
            # The launcher's output size: used exactly, over the picture mode's and the F10 menu's.
            elseif ($k -eq 'RESOLUTION' -and $v -cmatch '^\d{3,4}x\d{3,4}$') {
                if ([string]::IsNullOrWhiteSpace($env:BOGDY_RESOLUTION)) { $env:BOGDY_RESOLUTION = $v; $env:VICTORY_RESOLUTION_SOURCE = 'picked' }
            }
            # V2.2: the launcher's render scale and frame generation are the start values the F10 menu can change
            # (BOGDY_<X>_DEFAULT): they no longer fix and lock the menu's rows. HDR is only sent as off (0).
            elseif ($k -eq 'UPSCALER_SCALE' -and $v -match '^[A-Za-z0-9.]{1,8}$') { $env:BOGDY_UPSCALER_SCALE_DEFAULT = $v }
            elseif ($k -eq 'FRAME_GENERATION' -and $v -match '^[A-Za-z0-9.]{1,8}$') { $env:BOGDY_FRAME_GENERATION_DEFAULT = $v }
            # The vendor whose card a hybrid laptop runs on, and NVIDIA's opt-in MFG unlocker.
            elseif ($k -eq 'GPU_VENDOR' -and $v -match '^(AMD|NVIDIA)$') { Set-Item "env:BOGDY_$k" $v }
            elseif ($k -eq 'MFG_UNLOCKER' -and $v -match '^[01]$') { Set-Item "env:BOGDY_$k" $v }
            # The vehicle camera's auto-center (on|off); auto, the launcher's default, sends nothing and leaves it to
            # the F10 menu / bindings.ini (a change there wins for the run).
            elseif ($k -eq 'VEHICLE_AUTO_CENTER' -and $v -match '^(on|off)$') { Set-Item "env:BOGDY_$k" $v.ToLowerInvariant() }
            elseif ($k -eq 'VEHICLE_AUTO_CENTER') { }
            elseif ($k -eq 'REVERB_BYPASS' -and $v -eq '1') { $env:BOGDY_REVERB_BYPASS = '1' }
            # The launcher's Ultrawide On / Off; Auto, its default, sends nothing and leaves it to the F10 menu.
            elseif ($k -eq 'ULTRAWIDE' -and $v -cmatch '^(on|off)$') { $env:BOGDY_ULTRAWIDE = $v }
            # The title's stream budget (lower only; 0 = the title's own) and the card budget the layer goes by
            # (--card-budget), both in MB: PLAY_AMD.ps1 turns them into the engine's arguments.
            elseif ($k -eq 'STREAM_BUDGET_MB' -and $v -match '^\d{1,5}$') { $env:VICTORY_STREAM_BUDGET_MB = $v }
            elseif ($k -eq 'CARD_BUDGET_MB' -and $v -match '^\d{1,6}$') { $env:VICTORY_CARD_BUDGET_MB = $v }
            # The launcher's VRAM/texture room (AMD path; the engine logs each).
            elseif ($k -in @('VRAM_TARGET_PCT', 'AMD_VRAM_PCT') -and $v -match '^\d{1,2}$') { Set-Item "env:BOGDY_$k" $v }
            elseif ($k -eq 'KEPT_MIPS_MB' -and $v -match '^\d{1,5}$') { $env:BOGDY_KEPT_MIPS_MB = $v }
            elseif ($k -eq 'DSTORAGE_WORKERS' -and $v -match '^\d{1,2}$') { $env:BOGDY_DSTORAGE_WORKERS = $v }
            elseif ($k -eq 'INFLATE_CACHE_MB' -and $v -match '^\d{1,4}$') { $env:BOGDY_INFLATE_CACHE_MB = $v }
            elseif ($k -eq 'VRAM_GUARD' -and $v -match '^[01]$') { $env:BOGDY_VRAM_GUARD = $v }
        }
    }

    # 3. Folders and switches for every card.
    $oldCache = Join-Path (Split-Path -Parent $Cache) ('la' + 'rp-cache')
    if ((Test-Path -LiteralPath $oldCache) -and -not (Test-Path -LiteralPath $Cache)) { Rename-Item -LiteralPath $oldCache -NewName (Split-Path -Leaf $Cache) }
    $env:BOGDY_CACHE_DIR = $Cache
    $env:BOGDY_DATA_DIR = $Data
    # One spelling for PLAY and PREPARE (the value is part of the identity).
    if ($GameDirectory) { $env:BOGDY_GAME_DIR = (Get-Item -LiteralPath $GameDirectory -ErrorAction Stop).FullName.TrimEnd('\') }
    $env:BOGDY_FSR_PATH = Join-Path $Root 'fsr'
    if (Test-Path -LiteralPath (Join-Path $Root 'dlss')) { $env:BOGDY_DLSS_PATH = Join-Path $Root 'dlss' }
    # (BOGDY_DS_TRIGGERS is no longer set here: the engine's default is on and the F10 DualSense row changes it.)
    foreach ($pair in @(@('BOGDY_PROMPTS', 'auto'), @('BOGDY_PRELOAD_THREADS', 'max'))) {
        if ([string]::IsNullOrWhiteSpace([Environment]::GetEnvironmentVariable($pair[0]))) { Set-Item "env:$($pair[0])" $pair[1] }
    }
    # The launcher's 'detail' profiles have no mip bias since V2.1; the test profiles keep -0.5 (the only
    # part of them this engine reads). Every card.
    if ($TextureProfile -notin 'default','detail','detail-and-streaming') {
        $env:BOGDY_MIP_BIAS = '-0.5'
        Write-Host 'Texture test: mip bias -0.5'
    }

    $vendor = Get-BogdyGpuVendor -Requested $env:BOGDY_GPU_VENDOR
    # First start (PREPARE or PLAY), every card: this release's tested settings, never written over a player's own
    # file. A card that is not AMD's gets only those no vendor's measurements stand behind.
    $defaultSettings = Join-Path $PSScriptRoot 'default-settings.ini'
    $titleData = Join-Path $Data '7952987A'
    if ((Test-Path -LiteralPath $defaultSettings -PathType Leaf) -and -not (Test-Path -LiteralPath (Join-Path $titleData 'settings.ini'))) {
        $settings = Get-Content -LiteralPath $defaultSettings -Raw -Encoding UTF8
        # A screen of 1080 lines or fewer renders at its own size, not at 1440p.
        $height = 0
        try { $height = [int](Get-CimInstance Win32_VideoController -ErrorAction Stop | Measure-Object CurrentVerticalResolution -Maximum).Maximum } catch {}
        if ($height -gt 0 -and $height -le 1080) { $settings = $settings -replace '(?m)^resolution = 2560x1440', 'resolution = 1920x1080' }
        # Those picks were tested on Radeon: a GeForce keeps the engine's own for these.
        $card = ''
        try { $card = (Get-CimInstance Win32_VideoController -ErrorAction Stop).Name -join ' ' } catch {}
        if ($vendor -ne 'AMD' -or ($card -match 'NVIDIA' -and $card -notmatch 'Radeon RX')) {
            $settings = $settings -replace '(?m)^(upscaler|upscaler_sharpening|fsr_version|frame_generator|ray_tracing|antilag2|reflex|directional_shadow_quality|local_shadow_quality|reflection_quality|tex_lod_scale_global) = [^\r\n]+', '$1 = default'
        }
        # Radeon before RDNA 2 (no DP4a on most; XeSS frame generation untested there): FSR 3.1's.
        if ($vendor -eq 'AMD' -and (Test-BogdyOlderRadeon $card)) { $settings = $settings -replace '(?m)^frame_generator = xess', 'frame_generator = fsr' }
        New-Item -ItemType Directory -Force $titleData | Out-Null
        Set-Content -LiteralPath (Join-Path $titleData 'settings.ini') -Value $settings -NoNewline -Encoding utf8NoBOM
        New-Item -ItemType File -Path (Join-Path $titleData 'victory-tested-settings-v23') -Force | Out-Null
    }
    elseif ($vendor -eq 'AMD') {
        Update-BogdyTestedSetting -TitleData $titleData -CardMB ([long]((Get-BogdyCardMemoryBytes) / 1MB))
    }
    # The output size (every card), after the first-run copy so a first start reads it too. The launcher's picture
    # mode (VICTORY_PICTURE_MODE) gives its own, a size the player picked in the F10 menu wins over it.
    Set-BogdyOutputSize -Data $Data
    # The launcher's ray tracing On: a preset the F10 menu left at 'off' gives way to the full one for this start.
    if ($rtAsked -and "$env:VICTORY_F10_START" -notmatch '(^|;)!?ray_tracing=' -and
        (Get-BogdySavedSetting -Data $Data -Key 'ray_tracing') -eq 'off') {
        $env:VICTORY_F10_START = (@($env:VICTORY_F10_START, 'ray_tracing=full') | Where-Object { $_ }) -join ';'
        Write-Host 'Ray tracing on (launcher): the full preset for this start (the F10 menu has it off).'
    }
    $pictureMode = Get-BogdyPictureMode -Name $env:VICTORY_PICTURE_MODE
    if ($pictureMode) {
        Write-Host "Picture mode $($env:VICTORY_PICTURE_MODE): Xbox $($pictureMode.Console), output size $(if ($env:BOGDY_RESOLUTION) { $env:BOGDY_RESOLUTION } else { "the title's own" })."
    }
    # 4. AMD only. A value the caller set wins (0 turns a switch off).
    if ($vendor -ne 'AMD') {
        Write-Host "Card: $vendor; the engine's own defaults (no AMD-only settings)"
        if ($vendor -eq 'INTEL') { Write-Host 'Intel Arc support is experimental: not tested on an Arc card by this project.' }
        return $vendor
    }
    # V2.3: ray tracing fully off hung an RX 9060 XT (DEVICE_HUNG). From RDNA 2 on, 'off' (launcher or F10)
    # runs the title's lowest ray-tracing preset instead.
    $rtOff = $env:BOGDY_RT -eq 'off'
    # VICTORY_RT_OFF_FROM_FILE: the 'off' is the player's own F10 choice (settings.ini), not a caller's. The engine
    # then keeps the F10 row at 'off' and editable (the choice stays in the file and in force after a restart);
    # a caller's or the launcher's BOGDY_RT=off keeps its row fixed, as any variable does.
    $rtOffFromFile = $false
    if ([string]::IsNullOrWhiteSpace($env:BOGDY_RT)) {
        $rtOffFromFile = $rtOff = [bool](Get-ChildItem -LiteralPath $Data -Directory -ErrorAction SilentlyContinue |
            ForEach-Object { Join-Path $_.FullName 'settings.ini' } | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
            Where-Object { Select-String -LiteralPath $_ -Pattern '^\s*host_ray_tracing\s*=\s*off\s*$' -Quiet })
    }
    $cardNames = try { (Get-CimInstance Win32_VideoController -ErrorAction Stop).Name -join ' ' } catch { '' }
    # VICTORY_RT_TRUE_OFF=1 keeps the full off, to reproduce the hang with BOGDY_D3D12_DRED=1.
    if ($rtOff -and "$env:VICTORY_RT_TRUE_OFF" -ne '1' -and -not (Test-BogdyOlderRadeon $cardNames)) {
        $env:BOGDY_RT = 'hardware'
        $env:BOGDY_RT_PRESET = 'off'
        if ($rtOffFromFile) { $env:VICTORY_RT_OFF_FROM_FILE = '1' }
        Write-Host 'Ray tracing off: the lowest preset (full off hangs some Radeon cards).'
    }
    $amd = [ordered]@{
        # 32-lane waves: half the driver's compile time of the long compute pipelines (RX 9060 XT).
        'BOGDY_HOST_MAX_WAVE' = '32'
        'BOGDY_ASYNC_COMPUTE' = '1'
        # RDNA 4 first-world-frame TLAS hang fix: hold tracing dispatches for the first 60
        # frames after world entry and loading screens. Runtime-only: no cache rebuild.
        'BOGDY_RT_HOLD_FRAMES' = '60'
        # V2.3 (user-tested): roads streamed in late without stopping; more staging and the decode
        # workers above normal priority.
        'BOGDY_DSTORAGE_STAGING_MB' = '256'
        'BOGDY_DSTORAGE_PRIORITY' = 'above'
        # V2.4 (user-tested twice on a 6c/12t Ryzen: 0.9 hitches over 100 ms per minute against 2.5; roads and picture unchanged):
        # the translator a submission waits for, and the thread that rewrites a global table, run one step higher while they
        # are waited for, and the decode workers let them go first. No change of quality; each is switchable below.
        'BOGDY_THIN_BOOST' = 'highest'
        'BOGDY_THIN_REWRITE_BOOST' = '1'
        'BOGDY_DSTORAGE_YIELD_MS' = '4'
        # Diagnostic line (who finished last) for any submission that waits 30 ms or more; other cards: off.
        'BOGDY_THIN_SLOW_MS' = '30'
        # FSR frame generation without AMD's own swap chain: with it, HUD and text showed doubled.
        'BOGDY_FSR_FG_PROXY' = '0'
        # V1.3 CPU savings, off in the engine by default.
        'BOGDY_OPT_VIEW_MIRROR' = '1'
        'BOGDY_OPT_RELEASE_HELD' = '1'
        # V2.1 test3 (user-tested): the fed heap's queue per announcing thread and a core of its own for the
        # title's main thread; cold work skipped.
        'BOGDY_FEED_QUEUES' = '1'
        'BOGDY_CORE_THREADS' = 'main'
        'BOGDY_COLD_SKIP' = '1'
    }
    # V2.1 (user-tested on a 6c/12t Ryzen): 6 sub-render workers (engine: 8) on 12 logical processors or fewer.
    $logicalProcessors = [Environment]::ProcessorCount
    if ($logicalProcessors -le 12) { $amd['BOGDY_SUBRENDER_WORKERS'] = '6' }
    # VRAM saving (V1.8/V2.1, user-tested): kept mip levels capped at 1024 MB, card memory target 88%.
    # V2.3: 2048 MB from 15 GB on: at 1024 a 16 GB card dropped thousands of kept textures every 5 s
    # (#168); pressure past the target still trims them.
    # VICTORY_VRAM_SAVING=0 turns it off.
    $vramSaving = "$env:VICTORY_VRAM_SAVING" -notmatch '^\s*0\s*$'
    if ($vramSaving) { $amd['BOGDY_KEPT_MIPS_MB'] = $(if ((Get-BogdyCardMemoryBytes) -ge 15GB) { '2048' } else { '1024' }); $amd['BOGDY_VRAM_TARGET_PCT'] = '88' }
    # Frame generation pacing tuning, as the tested V2.2 road profile.
    $amd['BOGDY_FSR_FG_PACING_TUNING'] = '1'
    foreach ($name in $amd.Keys) {
        if ([string]::IsNullOrWhiteSpace([Environment]::GetEnvironmentVariable($name))) { Set-Item "env:$name" $amd[$name] }
    }
    # V2.2 preload (AMD): with 16 GB of RAM or more the pipelines drawn in
    # earlier sessions stay made and every non-depth-tested one is preloaded at the start, so nothing is made again
    # in play; 32 GB or more also keeps the quad variants. The player is held until all are made
    # (BOGDY_PRELOAD_HOLD, the engine's default). A value the caller set wins.
    $ramGb = [Math]::Round((Get-CimInstance -ClassName Win32_ComputerSystem -ErrorAction SilentlyContinue).TotalPhysicalMemory / 1GB)
    $preload = [ordered]@{}
    if ($ramGb -ge 16) { $preload['BOGDY_KEEP_DRAWN_PIPELINES'] = '1'; $preload['BOGDY_PRELOAD_NO_DEPTH'] = 'all' }
    if ($ramGb -ge 32) { $preload['BOGDY_KEEP_QUAD'] = 'all' }
    foreach ($name in $preload.Keys) {
        if ([string]::IsNullOrWhiteSpace([Environment]::GetEnvironmentVariable($name))) { Set-Item "env:$name" $preload[$name] }
    }
    Write-Host "Preload: RAM $ramGb GB; kept drawn $(if ($env:BOGDY_KEEP_DRAWN_PIPELINES) { $env:BOGDY_KEEP_DRAWN_PIPELINES } else { 'engine default' }), no-depth $(if ($env:BOGDY_PRELOAD_NO_DEPTH) { $env:BOGDY_PRELOAD_NO_DEPTH } else { 'engine default' }), quad $(if ($env:BOGDY_KEEP_QUAD) { $env:BOGDY_KEEP_QUAD } else { 'engine default' })"
    # The launcher's "texture room %" is the card memory target as a share of the budget (the engine takes
    # 50-95). 80 is the untouched default of launchers up to 1.4.0, which always send it: target unchanged.
    if ($null -ne $TextureRoomPercent -and $TextureRoomPercent -ne 80) {
        $env:BOGDY_VRAM_TARGET_PCT = "$([Math]::Min([int]$TextureRoomPercent, 95))"
        Write-Host "Texture room: card memory target $env:BOGDY_VRAM_TARGET_PCT% of the budget"
    }
    elseif ($null -ne $TextureRoomPercent) { Write-Host 'Texture room: 80 (launcher default), target unchanged' }
    Write-Host "Card: AMD; $logicalProcessors logical processors, sub-render workers $(if ($env:BOGDY_SUBRENDER_WORKERS) { $env:BOGDY_SUBRENDER_WORKERS } else { "the engine's" }), fed-heap queues $env:BOGDY_FEED_QUEUES, main-thread core $env:BOGDY_CORE_THREADS"
    Write-Host "VRAM saving: $(if ($vramSaving) { "on (kept mips $env:BOGDY_KEPT_MIPS_MB MB, target $env:BOGDY_VRAM_TARGET_PCT%)" } else { 'off (VICTORY_VRAM_SAVING=0)' })"
    $vendor
}
