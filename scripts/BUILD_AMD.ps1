# VIctory Bogdy AMD beta23: builds victory-amd.exe (bogdy's program) with the `amd` profile
# (fat LTO, one code unit) for a processor target, into build\artifacts\<commit>-<time>\,
# with its SHA-256 and a build-info.json the launcher and the start script read.
param(
    # x86-64-v3 (AVX2/BMI2/FMA) runs on every Ryzen and on Intel since Haswell. znver2 also turns on
    # AMD-only SSE4a, which LLVM may emit, so a znver2 build can fault on Intel processors: keep it for Zen-only tests.
    [ValidateSet('generic','x86-64-v3','znver2')][string]$CpuTarget = 'x86-64-v3'
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
if (Get-Process victory-amd -ErrorAction SilentlyContinue) { throw 'The game is running: not building.' }
$commit = (& git -C $root rev-parse --short=8 HEAD).Trim()
$dirty = [bool]@(& git -C $root status --porcelain --untracked-files=no).Count
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$out = Join-Path $root "build\artifacts\$commit-$CpuTarget-$stamp"
New-Item -ItemType Directory -Force $out | Out-Null
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path ([Environment]::GetFolderPath('UserProfile')) '.cargo' }
$rustHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path ([Environment]::GetFolderPath('UserProfile')) '.rustup' }
$flags = @('-C', "target-cpu=$CpuTarget",
    '-C', 'link-arg=/PDBALTPATH:VIctoryBogdy.pdb',
    "--remap-path-prefix=$root=/source/victory-bogdy",
    "--remap-path-prefix=$cargoHome=/cargo",
    "--remap-path-prefix=$rustHome=/rustup")
$saved = @{ T = $env:CARGO_TARGET_DIR; F = $env:CARGO_ENCODED_RUSTFLAGS; R = $env:RUSTFLAGS }
try {
    $env:CARGO_TARGET_DIR = Join-Path $root "target-amd-$CpuTarget"
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
    $env:RUSTFLAGS = $null
    Push-Location $root
    & cargo build --profile amd --locked -p bogdy 2>&1 | Tee-Object -FilePath (Join-Path $out 'build.log')
    if ($LASTEXITCODE) { throw "cargo build failed ($LASTEXITCODE)" }
} finally {
    Pop-Location
    $env:CARGO_TARGET_DIR = $saved.T; $env:CARGO_ENCODED_RUSTFLAGS = $saved.F; $env:RUSTFLAGS = $saved.R
}
$built = Join-Path $root "target-amd-$CpuTarget\amd\bogdy.exe"
$exe = Join-Path $out 'victory-amd.exe'
Copy-Item -LiteralPath $built -Destination $exe
# The debug symbols of this exact exe (the link names it VIctoryBogdy.pdb): PROFILE_REPORT.ps1 resolves a BOGDY_PROFILE
# run's addresses to Rust function names with them. Not part of the package (PACKAGE_AMD.ps1 copies named files).
$pdb = [IO.Path]::ChangeExtension($built, '.pdb')
if (Test-Path -LiteralPath $pdb) { Copy-Item -LiteralPath $pdb -Destination (Join-Path $out 'VIctoryBogdy.pdb') } else { Write-Warning "No ${pdb}: a profile run of this build cannot name its functions." }
# build.rs compiles the replacement shaders into <repo>\target\shader-replace whatever the target folder.
Copy-Item -Recurse -LiteralPath (Join-Path $root 'target\shader-replace') -Destination (Join-Path $out 'shader-replace')
Copy-Item -Recurse -LiteralPath (Join-Path $root 'target\shader-replace-amd') -Destination (Join-Path $out 'shader-replace-amd')
$sha = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
[ordered]@{ commit = $commit; dirty = $dirty; cpuTarget = $CpuTarget; profile = 'amd'; sha256 = $sha; built = (Get-Date).ToString('o') } |
    ConvertTo-Json | Set-Content -LiteralPath (Join-Path $out 'build-info.json') -Encoding utf8
"$sha  victory-amd.exe" | Set-Content -LiteralPath (Join-Path $out 'SHA256.txt') -Encoding ascii
Write-Output "BUILT=$out"
Write-Output "SHA256=$sha"
