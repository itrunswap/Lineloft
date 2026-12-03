[CmdletBinding()]
Param(
    [Parameter()][Alias('i')][switch]$Install,
    [Parameter()][Alias('h')][switch]$Help,
    [Parameter()][Alias('a')][string]$Architecture = 'x86_64',
    [Parameter()][string]$Output
)

$ErrorActionPreference = 'Stop'
if ($Help) {
    Write-Output 'Build a Lineloft Windows x64 installer. Usage: script/bundle-windows.ps1 [-Output directory] [-Install]'
    exit 0
}
if ($Architecture -notin @('x86_64', 'x64', 'amd64')) {
    throw 'The Windows installer targets x64. Build and package on a Windows x64 host.'
}

Push-Location (Join-Path $PSScriptRoot '..')
try {
    if (-not $Output) {
        $Output = Join-Path 'dist/lineloft' ('windows-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
    }
    python script/lineloft/develop.py build --profile release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    python script/lineloft/package.py --profile release --installer --output $Output
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    if ($Install) {
        $installer = Get-ChildItem -LiteralPath $Output -Filter '*-setup.exe' -File
        & $installer.FullName
        exit $LASTEXITCODE
    }
} finally {
    Pop-Location
}
