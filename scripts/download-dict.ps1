$ErrorActionPreference = "Stop"

if (-not $env:APPDATA) {
    throw "APPDATA is not set."
}

$dictUrl = "https://github.com/skywind3000/ECDICT/releases/download/1.0.28/ecdict-sqlite-28.zip"
$targetDir = Join-Path $env:APPDATA "SubEcho"
$destination = Join-Path $targetDir "ecdict.db"
$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("subecho-dict-" + [guid]::NewGuid().ToString("N"))
$zipPath = Join-Path $tempRoot "ecdict.zip"
$extractDir = Join-Path $tempRoot "unzipped"

New-Item -ItemType Directory -Force -Path $targetDir | Out-Null
New-Item -ItemType Directory -Force -Path $extractDir | Out-Null

Write-Host "Downloading ECDICT to $zipPath"
Invoke-WebRequest -Uri $dictUrl -OutFile $zipPath

Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force

$source = Join-Path $extractDir "stardict.db"
if (-not (Test-Path -LiteralPath $source)) {
    throw "stardict.db was not found in the downloaded archive."
}

Copy-Item -LiteralPath $source -Destination $destination -Force
Write-Host "Dictionary downloaded to: $destination"

Remove-Item -LiteralPath $tempRoot -Recurse -Force
