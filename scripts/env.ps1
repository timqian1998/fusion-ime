# Usage (PowerShell, from repo root):  . scripts/env.ps1
# Keeps build outputs and large data OUTSIDE the repo (the repo lives in OneDrive and must stay small).

if (-not $env:FUSION_IME_HOME) {
    $env:FUSION_IME_HOME = Join-Path $env:LOCALAPPDATA 'fusion-ime'
}
# Give each task copy and linked worktree its own build and web trial directories.
$repoRoot = Split-Path -Parent $PSScriptRoot
$homeRoot = [IO.Path]::GetFullPath($env:FUSION_IME_HOME).TrimEnd('\', '/')
$workRoot = Join-Path $homeRoot 'work'
$checkoutSuffix = ''
if ($repoRoot.StartsWith($workRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
    $checkoutSuffix = '-' + (Split-Path -Leaf $repoRoot)
} elseif ($repoRoot.StartsWith($homeRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
    # Any other copy under FUSION_IME_HOME (for example validation/<name>) must not share the
    # main target dir: Cargo hashes workspace members by relative path, so two copies of the
    # repo in one target dir overwrite each other's artifacts and fingerprints.
    $checkoutSuffix = '-' + ($repoRoot.Substring($homeRoot.Length + 1) -replace '[\\/]+', '-')
} elseif (Test-Path -LiteralPath (Join-Path $repoRoot '.git') -PathType Leaf) {
    # A linked git worktree (for example .claude/worktrees/<name>) has a .git file, not a
    # directory. It must not share the main checkout's target dir either.
    $checkoutSuffix = '-wt-' + (Split-Path -Leaf $repoRoot)
}
$env:CARGO_TARGET_DIR = Join-Path $env:FUSION_IME_HOME "target$checkoutSuffix"
$env:FUSION_WEB_TRY_DIR = Join-Path $env:FUSION_IME_HOME "web-try$checkoutSuffix"
$env:PYTHONDONTWRITEBYTECODE = '1'
# Shared crate cache: the Codex sandbox cannot reach crates.io (Schannel error),
# so crates fetched by a normal session here are reused offline inside the sandbox.
if (-not $env:CARGO_HOME) {
    $env:CARGO_HOME = Join-Path $env:FUSION_IME_HOME 'cargo'
}

foreach ($dir in @($env:FUSION_IME_HOME, $env:CARGO_TARGET_DIR,
                   (Join-Path $env:FUSION_IME_HOME 'raw'),
                   (Join-Path $env:FUSION_IME_HOME 'build'))) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
}

# Make rustup/cargo visible in this session if installed but not yet on PATH
$cargoBin = Join-Path $HOME '.cargo\bin'
if ((Test-Path $cargoBin) -and -not (($env:PATH -split ';') -contains $cargoBin)) {
    $env:PATH = "$cargoBin;$env:PATH"
}

Write-Host "FUSION_IME_HOME    = $env:FUSION_IME_HOME"
Write-Host "CARGO_TARGET_DIR   = $env:CARGO_TARGET_DIR"
Write-Host "FUSION_WEB_TRY_DIR = $env:FUSION_WEB_TRY_DIR"
Write-Host "CARGO_HOME         = $env:CARGO_HOME"
