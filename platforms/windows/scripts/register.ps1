$ErrorActionPreference = 'Stop'

if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
    throw 'Run this script in 64-bit PowerShell on x64 Windows.'
}
$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script from an elevated PowerShell. COM registration writes to HKLM.'
}

if (Test-Path -LiteralPath 'HKLM:/SOFTWARE/Microsoft/Windows/CurrentVersion/Uninstall/Fusion IME') {
    Write-Warning 'Fusion IME is installed. Development registration will replace its 64-bit COM server path.'
}

$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../../..')).Path
Push-Location -LiteralPath $repoRoot
try {
    . (Join-Path $repoRoot 'scripts/env.ps1')
    $target = 'x86_64-pc-windows-msvc'
    $cargoArgs = @('build', '--locked', '--release', '-p', 'fusion-tsf', '--lib',
        '--bin', 'fusion-settings', '--target', $target)
    & cargo @cargoArgs
    $buildExit = $LASTEXITCODE
    if ($buildExit -ne 0) { throw "Cargo build failed with exit code $buildExit." }

    $outputDir = Join-Path $env:CARGO_TARGET_DIR "$target/release"
    $installDir = Join-Path $env:LOCALAPPDATA 'fusion-ime/tsf'
    New-Item -ItemType Directory -Force -Path $installDir | Out-Null
    $dll = Join-Path $installDir 'fusion_tsf.dll'

    foreach ($name in @('LICENSE', 'THIRD_PARTY_NOTICES.md')) {
        Copy-Item -LiteralPath (Join-Path $repoRoot $name) -Destination (Join-Path $installDir $name) -Force
    }
    # Per-sentence attribution archive linked from the notices.
    # Made by: python tools/build_notices.py --attribution-dir "$env:FUSION_IME_HOME/notices"
    $attribution = Join-Path $env:FUSION_IME_HOME 'notices/third-party-attribution.zip'
    if (Test-Path -LiteralPath $attribution) {
        Copy-Item -LiteralPath $attribution -Destination (Join-Path $installDir 'third-party-attribution.zip') -Force
    } else {
        Write-Warning "Attribution archive not found: $attribution"
    }

    foreach ($name in @('fusion-settings.exe', 'fusion_tsf.dll')) {
        $source = Join-Path $outputDir $name
        $destination = Join-Path $installDir $name
        $stem = [IO.Path]::GetFileNameWithoutExtension($name)
        $extension = [IO.Path]::GetExtension($name)

        # A copy still loaded by a running program stays until next time.
        Get-ChildItem -LiteralPath $installDir -Filter "$stem.old-*$extension" -File -ErrorAction SilentlyContinue |
            ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }

        # Stage the new file before touching the installed copy. Windows can
        # rename a loaded DLL or running EXE even when it cannot overwrite it.
        $stamp = (Get-Date -Format 'yyyyMMddHHmmssfff') + '-' + $PID
        $staged = Join-Path $installDir "$stem.new-$stamp$extension"
        Copy-Item -LiteralPath $source -Destination $staged
        try {
            if (Test-Path -LiteralPath $destination) {
                $parked = "$stem.old-$stamp$extension"
                Rename-Item -LiteralPath $destination -NewName $parked
                try {
                    Rename-Item -LiteralPath $staged -NewName $name
                }
                catch {
                    Rename-Item -LiteralPath (Join-Path $installDir $parked) -NewName $name
                    throw
                }
                Remove-Item -LiteralPath (Join-Path $installDir $parked) -Force -ErrorAction SilentlyContinue
                if (Test-Path -LiteralPath (Join-Path $installDir $parked)) {
                    Write-Host "The previous $name is still running as $parked until it is closed."
                }
            }
            else {
                Rename-Item -LiteralPath $staged -NewName $name
            }
        }
        finally {
            if (Test-Path -LiteralPath $staged) {
                Remove-Item -LiteralPath $staged -Force
            }
        }
    }

    $regsvr = Join-Path $env:SystemRoot 'System32/regsvr32.exe'
    $regsvrArgs = @('/s', $dll)
    & $regsvr @regsvrArgs | Out-Null
    $registerExit = $LASTEXITCODE
    if ($registerExit -ne 0) { throw "Registration failed with exit code $registerExit. Check LOCALAPPDATA/fusion-ime/logs." }
    Write-Host "Registered $dll"
}
finally {
    Pop-Location
}
