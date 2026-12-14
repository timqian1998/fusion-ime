$ErrorActionPreference = 'Stop'

function Get-FusionCCompiler {
    $compiler = Get-Command cl.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($compiler) { return $compiler.Source }

    $installer = [Environment]::GetFolderPath('ProgramFilesX86')
    $vswhere = Join-Path $installer 'Microsoft Visual Studio/Installer/vswhere.exe'
    if (-not (Test-Path -LiteralPath $vswhere)) { return }
    $vsArgs = @('-latest', '-products', '*', '-requires',
        'Microsoft.VisualStudio.Component.VC.Tools.x86.x64', '-find',
        'VC/Auxiliary/Build/vcvarsall.bat')
    $vcvars = & $vswhere @vsArgs | Select-Object -First 1
    if (-not $vcvars) { return }

    $rustInfo = rustc --print cfg
    if ($LASTEXITCODE -ne 0) { throw 'Could not determine the Rust target architecture.' }
    $architecture = switch -Exact ($rustInfo) {
        'target_arch="x86_64"' { 'x64' }
        'target_arch="x86"' { 'x86' }
        'target_arch="aarch64"' { 'amd64_arm64' }
    }
    if (-not $architecture) { throw 'Unsupported MSVC architecture.' }

    # vcvarsall.bat must run in cmd.exe. Import only the compiler environment.
    $startup = New-Object System.Diagnostics.ProcessStartInfo
    $startup.FileName = $env:ComSpec
    $startup.UseShellExecute = $false
    $startup.RedirectStandardOutput = $true
    $startup.EnvironmentVariables['FUSION_IME_VCVARS'] = $vcvars
    $startup.EnvironmentVariables['PATH'] = (Split-Path -Parent $vswhere) + ';' + $env:PATH
    $startup.Arguments = '/d /c call "%FUSION_IME_VCVARS%" ' + $architecture +
        ' >nul && set PATH && set INCLUDE && set LIB'
    $process = [System.Diagnostics.Process]::Start($startup)
    try {
        $compilerEnvironment = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        if ($process.ExitCode -ne 0) { throw 'MSVC compiler environment setup failed.' }
    }
    finally {
        $process.Dispose()
    }
    foreach ($line in ($compilerEnvironment -split '\r?\n')) {
        if ($line -match '^(PATH|INCLUDE|LIB|LIBPATH)=(.*)$') {
            [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2])
        }
    }
    $compiler = Get-Command cl.exe -CommandType Application -ErrorAction SilentlyContinue
    if ($compiler) { return $compiler.Source }
}

Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    . "$PSScriptRoot/env.ps1"

    cargo fmt --check
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    cargo clippy --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    # Mirror the macOS clippy run: on non-Windows targets fusion-tsf only builds its
    # tests, so code used only by its Windows layer shows up as dead code there.
    $macTarget = 'aarch64-apple-darwin'
    $sysroot = (rustc --print sysroot).Trim()
    if (Test-Path -LiteralPath (Join-Path $sysroot "lib/rustlib/$macTarget")) {
        cargo clippy --workspace --all-targets --target $macTarget -- -D warnings
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } else {
        Write-Warning "Rust target $macTarget is not installed; skipping the macOS clippy run (rustup target add $macTarget)."
    }

    $x86Target = 'i686-pc-windows-msvc'
    if (Test-Path -LiteralPath (Join-Path $sysroot "lib/rustlib/$x86Target")) {
        cargo clippy --workspace --all-targets --target $x86Target -- -D warnings
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } else {
        Write-Warning "Rust target $x86Target is not installed; skipping the x86 clippy run (rustup target add $x86Target)."
    }

    cargo test
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    python -B -m unittest tools.test_build_web_try
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    python -B tools/build_web_try.py --check
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    cargo test -p fusion-playground --test server browser_keyboard -- --ignored --nocapture
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $compiler = Get-FusionCCompiler
    if ($compiler) {
        cargo build -p fusion-ffi
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        $smoke = Join-Path $env:CARGO_TARGET_DIR ('ffi-c-smoke-' + [Guid]::NewGuid().ToString('N'))
        $fixture = Join-Path $smoke 'dict'
        cargo run -p fusion-ffi --example c_fixture -- $fixture
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        cargo run --quiet -p fusion-cli -- verify-dict (Join-Path $fixture 'session')
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

        $repo = (Get-Location).Path
        $include = Join-Path $repo 'engine/fusion-ffi/include'
        $source = Join-Path $repo 'engine/fusion-ffi/tests/c/smoke.c'
        $debug = Join-Path $env:CARGO_TARGET_DIR 'debug'
        Copy-Item -LiteralPath (Join-Path $debug 'fusion_ffi.dll') -Destination $smoke
        Push-Location -LiteralPath $smoke
        try {
            $clArgs = @('/nologo', '/std:c11', '/W4', '/WX', '/MD', '/I', $include,
                $source, '/Fefusion-ffi-c-smoke.exe', (Join-Path $debug 'fusion_ffi.dll.lib'))
            & $compiler @clArgs
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

            & '.\fusion-ffi-c-smoke.exe' 'dict'
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        }
        finally {
            Pop-Location
        }
    }
    else {
        Write-Host 'Skipping fusion-ffi C smoke test: cl.exe was not found.'
    }
    python -B -m unittest discover -s tools/eval
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    python -B -m unittest tools.test_build_notices
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    python -B -m unittest tools.test_package_windows
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    python tools/build_notices.py --check
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    python -B -m unittest tools.test_build_icons
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    if (Test-Path -LiteralPath 'tools/test_export_public.py' -PathType Leaf) {
        python -B -m unittest tools.test_export_public tools.test_pages_workflow
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    python tools/build_icons.py --check
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    cargo run --quiet -p fusion-cli -- eval --set data/fixtures/eval_smoke.tsv --scheme quanpin --dict fixtures
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    python tools/check_size.py
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    # These compare real words and names, so they need the full dictionaries.
    cargo test --quiet --release -p fusion-cli --test candidates --test session -- --ignored
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    cargo run --quiet --release -p fusion-cli -- latency
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    cargo run --quiet --release -p fusion-cli -- latency --long-guard
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    cargo run --quiet --release -p fusion-cli -- memory
    exit $LASTEXITCODE
}
finally {
    Pop-Location
}
