param(
    [ValidateRange(0, 65535)]
    [int]$Port = 7878,
    [ValidateNotNullOrEmpty()]
    [string]$MemoryFile,
    [switch]$NoMemory
)

$ErrorActionPreference = 'Stop'
if ($MemoryFile -and $NoMemory) { throw 'Choose either -MemoryFile or -NoMemory.' }
$serverArgs = @('--port', $Port.ToString())
if ($MemoryFile) {
    $memoryPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($MemoryFile)
    if ($memoryPath.Contains('"') -or $memoryPath.EndsWith('\') -or $memoryPath.EndsWith('/')) {
        throw 'MemoryFile must be a file path.'
    }
    $serverArgs += @('--memory-file', ('"' + $memoryPath + '"'))
}
if ($NoMemory) { $serverArgs += '--no-memory' }
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    . "$PSScriptRoot/env.ps1"

    cargo build --release -p fusion-playground -p fusion-cli
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $runDir = Join-Path $env:FUSION_IME_HOME ('playground-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $runDir | Out-Null
    $outputLog = Join-Path $runDir 'stdout.log'
    $errorLog = Join-Path $runDir 'stderr.log'
    $launch = @{
        FilePath = Join-Path $env:CARGO_TARGET_DIR 'release/fusion-playground.exe'
        ArgumentList = $serverArgs
        WindowStyle = 'Hidden'
        RedirectStandardOutput = $outputLog
        RedirectStandardError = $errorLog
        PassThru = $true
    }
    $server = Start-Process @launch
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $server.Refresh()
        if ($server.HasExited) {
            Get-Content -LiteralPath $errorLog -Encoding UTF8
            throw "Playground exited with code $($server.ExitCode)."
        }
        $url = Get-Content -LiteralPath $outputLog -Encoding UTF8 -TotalCount 1
        if ($url -match '^http://127\.0\.0\.1:[0-9]+/$') {
            Write-Host "Playground: $url (PID $($server.Id))"
            Start-Process $url
            return
        }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    Stop-Process -InputObject $server
    throw "Playground did not start. See $errorLog"
}
finally {
    Pop-Location
}
