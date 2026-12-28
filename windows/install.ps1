<#
.SYNOPSIS
Install or remove Packet for the current Windows user.
.PARAMETER Uninstall
Remove Packet. Keeps the workspace and credentials.
#>
param([switch]$Uninstall)

$ErrorActionPreference = 'Stop'

$repo = Split-Path $PSScriptRoot
$root = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$binary = Join-Path $root 'bin\packet.exe'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'Packet.lnk'

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Cargo was not found. Install Rust from https://rustup.rs/ and open a new terminal.'
}
# Windows locks a running executable, so check before spending time on a build.
if (Get-Process packet -ErrorAction SilentlyContinue | Where-Object Path -eq $binary) {
    throw 'Packet is running. Close it and retry.'
}
# CreateShortcut loads the existing shortcut when there is one.
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
if ((Test-Path -LiteralPath $link) -and $shortcut.TargetPath -ne $binary) {
    throw "Shortcut opens another program: $link`nMove it aside and retry."
}

if ($Uninstall) {
    if (-not (Test-Path -LiteralPath $binary) -and -not (Test-Path -LiteralPath $link)) {
        Write-Host 'No Packet installation found.'
        return
    }
    if (Test-Path -LiteralPath $binary) {
        cargo uninstall --root $root packet-app
        if ($LASTEXITCODE) { throw 'Cargo could not remove Packet.' }
    }
    if (Test-Path -LiteralPath $link) { Remove-Item -LiteralPath $link }
    Write-Host 'Removed Packet. Your workspace and credentials are unchanged.'
} else {
    cargo install --locked --root $root --path (Join-Path $repo 'crates\packet-app')
    if ($LASTEXITCODE) { throw 'Cargo could not install Packet.' }
    $shortcut.TargetPath = $binary
    $shortcut.WorkingDirectory = $HOME
    $shortcut.Save()
    Write-Host "Installed $binary. Open Packet from the Start menu."
}
