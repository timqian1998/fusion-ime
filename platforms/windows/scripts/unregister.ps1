$ErrorActionPreference = 'Stop'

if ($env:PROCESSOR_ARCHITECTURE -ne 'AMD64') {
    throw 'Run this script in 64-bit PowerShell on x64 Windows.'
}
$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script from an elevated PowerShell. COM unregistration writes to HKLM.'
}

$installDir = Join-Path $env:LOCALAPPDATA 'fusion-ime/tsf'
$dll = Join-Path $installDir 'fusion_tsf.dll'
if (-not (Test-Path -LiteralPath $installDir -PathType Container)) {
    throw "The installation directory is missing at $installDir."
}

$hasDll = Test-Path -LiteralPath $dll -PathType Leaf
$files = @()
if ($hasDll) {
    $regsvr = Join-Path $env:SystemRoot 'System32/regsvr32.exe'
    $regsvrArgs = @('/u', '/s', $dll)
    & $regsvr @regsvrArgs | Out-Null
    $unregisterExit = $LASTEXITCODE
    if ($unregisterExit -ne 0) { throw "Unregistration failed with exit code $unregisterExit. Check LOCALAPPDATA/fusion-ime/logs." }
    $files += $dll
}

$settings = Join-Path $installDir 'fusion-settings.exe'
if (Test-Path -LiteralPath $settings -PathType Leaf) {
    $files += $settings
}
$files += @(Get-ChildItem -LiteralPath $installDir -Filter 'fusion-settings.old-*.exe' -File |
    Select-Object -ExpandProperty FullName)
$failed = @()
foreach ($path in $files) {
    try {
        Remove-Item -LiteralPath $path -Force
    }
    catch {
        $failed += $path
    }
}
if ($failed.Count -gt 0) {
    throw ('Close any loaded programs and the settings window, then retry removal of: ' +
        ($failed -join ', '))
}
if ($hasDll) {
    Write-Host 'Fusion IME unregistered.'
}
else {
    Write-Warning 'The installed DLL was already absent. Settings executable cleanup finished.'
}
