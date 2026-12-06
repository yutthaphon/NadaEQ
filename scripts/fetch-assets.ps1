#requires -Version 5.1
<#
.SYNOPSIS
  Downloads the WHQL-signed VB-Audio Virtual Cable driver pack required for
  bundling NadaEQ's 1-click Virtual Sink installer into src-tauri\resources\vbcable\.
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$destDir = Join-Path $root 'src-tauri\resources\vbcable'
New-Item -ItemType Directory -Force -Path $destDir | Out-Null

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$reqInf = Join-Path $destDir 'vbMmeCable64_win10.inf'
$reqSys = Join-Path $destDir 'vbaudio_cable64_win10.sys'

if ((Test-Path $reqInf) -and (Test-Path $reqSys)) {
    Write-Output "[OK] VB-Audio Virtual Cable WHQL driver files already present in $destDir"
    exit 0
}

Write-Output "[1/2] Downloading WHQL VB-Audio Virtual Cable Driver Pack..."
$zipPath = Join-Path $env:TEMP 'VBCABLE_Driver_Pack.zip'
$extDir  = Join-Path $env:TEMP 'VBCABLE_Driver_Pack_extract'

$urls = @(
    'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack43.zip',
    'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack45.zip'
)

$downloaded = $false
foreach ($u in $urls) {
    try {
        Invoke-WebRequest -Uri $u -OutFile $zipPath -UseBasicParsing -TimeoutSec 45
        $downloaded = $true
        Write-Output "  Downloaded from $u"
        break
    } catch {
        Write-Warning "  Mirror failed ($u): $_"
    }
}

if (-not $downloaded) {
    throw "Failed to download VB-Audio Virtual Cable driver pack. Download manually from https://vb-audio.com/Cable/ and extract driver files into $destDir"
}

Write-Output "[2/2] Extracting driver files to $destDir ..."
if (Test-Path $extDir) { Remove-Item $extDir -Recurse -Force }
Expand-Archive -Path $zipPath -DestinationPath $extDir -Force

$patterns = @(
    'vbMmeCable64_win10.inf',
    'vbaudio_cable64_win10.sys',
    'vbaudio_cable64arm_win10.sys',
    'vbaudio_cable64_win10.cat',
    '*.cer',
    'pin_in.ico',
    'pin_out.ico'
)

$copied = 0
foreach ($pat in $patterns) {
    $matches = Get-ChildItem -Path $extDir -Recurse -Filter $pat -ErrorAction SilentlyContinue
    foreach ($f in $matches) {
        Copy-Item -Path $f.FullName -Destination (Join-Path $destDir $f.Name) -Force
        $copied++
    }
}

Remove-Item $zipPath -Force -ErrorAction SilentlyContinue
Remove-Item $extDir -Recurse -Force -ErrorAction SilentlyContinue

if ((Test-Path $reqInf) -and (Test-Path $reqSys)) {
    Write-Output "[OK] Extracted $copied VB-Cable driver files -> $destDir"
} else {
    throw "Required INF/SYS files were not found inside archive."
}
