#requires -Version 5.1
<#
.SYNOPSIS
  Verifies or downloads the Microsoft WHQL-signed VB-Audio Virtual Cable driver pack
  required for bundling NadaEQ's 1-click Virtual Sink installer into src-tauri\resources\vbcable\.
  Enforces strict SHA-256 pinning against src-tauri\resources\vbcable\manifest.json (no TrustedPublisher certs).
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$destDir = Join-Path $root 'src-tauri\resources\vbcable'
New-Item -ItemType Directory -Force -Path $destDir | Out-Null

$pinnedHashes = @{
    'vbMmeCable64_win10.inf'       = '61c857be74831cc299d9be62f8d49d137f14063454fc54f859d5bc9b4b813daf'
    'vbaudio_cable64_win10.cat'    = '0a921ebadbe39cf3fa7c14ff37d1ca22565a9651244bd3ac177dc810bc99072e'
    'vbaudio_cable64_win10.sys'    = 'f01344602472f1b527de5ee98f18987c03db48fea444e457d061e937f1d531d5'
    'vbaudio_cable64arm_win10.sys' = '2dc35db3dfad0f25771a3e59af38e8b1268878ebe127476ea75fee109f2927dd'
    'pin_in.ico'                   = '934865449455103c1c5997d8220acd160c3891f8a870f8e745b743d12681ac42'
    'pin_out.ico'                  = 'e8728a811e1f1af7d2ba31f77e47d449d5bba091e3e89a0df325ac7a3e67652c'
}

function Test-PinnedDriverFiles {
    param([string]$Dir)
    $allOk = $true
    foreach ($kv in $pinnedHashes.GetEnumerator()) {
        $p = Join-Path $Dir $kv.Key
        if (-not (Test-Path $p)) {
            return $false
        }
        $actual = (Get-FileHash -Path $p -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actual -ne $kv.Value) {
            throw "SHA-256 mismatch for $($kv.Key): expected $($kv.Value), got $actual"
        }
    }
    $catPath = Join-Path $Dir 'vbaudio_cable64_win10.cat'
    $sig = Get-AuthenticodeSignature -FilePath $catPath
    if ($sig.Status -ne 'Valid' -or -not ($sig.SignerCertificate.Subject -like '*Microsoft Windows Hardware Compatibility Publisher*')) {
        throw "WHQL catalog signature invalid: status=$($sig.Status), subject=$($sig.SignerCertificate.Subject)"
    }
    return $allOk
}

# Remove legacy unpinned .cer files if any exist
Get-ChildItem -Path $destDir -Filter '*.cer' -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue

if (Test-PinnedDriverFiles -Dir $destDir) {
    Write-Output "[OK] All 6 VB-Audio Virtual Cable WHQL driver files verified (SHA-256 + Microsoft WHQL CAT) in $destDir"
    exit 0
}

[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
Write-Output "[1/3] Downloading official WHQL VB-Audio Virtual Cable Driver Pack (Pack45)..."
$zipPath = Join-Path $env:TEMP "VBCABLE_Driver_Pack45_$PID.zip"
$extDir  = Join-Path $env:TEMP "VBCABLE_Driver_Pack45_extract_$PID"
$url = 'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack45.zip'

try {
    Invoke-WebRequest -Uri $url -OutFile $zipPath -UseBasicParsing -TimeoutSec 45
    Write-Output "[2/3] Extracting and verifying SHA-256 pinned driver files..."
    if (Test-Path $extDir) { Remove-Item $extDir -Recurse -Force }
    Expand-Archive -Path $zipPath -DestinationPath $extDir -Force

    foreach ($name in $pinnedHashes.Keys) {
        $found = Get-ChildItem -Path $extDir -Recurse -Filter $name -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $found) {
            throw "Expected driver file '$name' not found inside downloaded archive."
        }
        $actual = (Get-FileHash -Path $found.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $expected = $pinnedHashes[$name]
        if ($actual -ne $expected) {
            throw "Downloaded archive SHA-256 mismatch for ${name}: expected $expected, got $actual"
        }
        Copy-Item -Path $found.FullName -Destination (Join-Path $destDir $name) -Force
    }

    Write-Output "[3/3] Verifying Microsoft WHQL catalog signature..."
    if (-not (Test-PinnedDriverFiles -Dir $destDir)) {
        throw "Final WHQL verification failed."
    }
    Write-Output "[OK] Verified & staged all 6 pinned WHQL VB-Cable files -> $destDir"
} finally {
    Remove-Item $zipPath -Force -ErrorAction SilentlyContinue
    Remove-Item $extDir -Recurse -Force -ErrorAction SilentlyContinue
}
