$ErrorActionPreference = "Stop"

function Get-ModelsDirectory {
    if (-not $env:APPDATA) {
        throw "APPDATA is not set."
    }

    return Join-Path (Join-Path $env:APPDATA "SubEcho") "models"
}

function Test-DownloadedFile {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path
    )

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Downloaded file was not created: $Path"
    }

    $file = Get-Item -LiteralPath $Path
    if ($file.Length -le 0) {
        throw "Downloaded file is empty: $Path"
    }
}

function Remove-PartialDownload {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path
    )

    if (Test-Path -LiteralPath $Path) {
        Remove-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    }
}

function Invoke-BitsDownload {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Uri,
        [Parameter(Mandatory = $true)]
        [string]$Destination
    )

    Start-BitsTransfer -Source $Uri -Destination $Destination
}

function Invoke-CurlDownload {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Uri,
        [Parameter(Mandatory = $true)]
        [string]$Destination
    )

    $curlCommandType = (Get-Command curl.exe -ErrorAction Stop).CommandType
    & curl.exe -L --fail --output $Destination $Uri
    if ($curlCommandType -eq "Application" -and $LASTEXITCODE -ne 0) {
        throw "curl.exe failed with exit code $LASTEXITCODE."
    }
}

function Save-WhisperModel {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Uri,
        [Parameter(Mandatory = $true)]
        [string]$Destination
    )

    try {
        Invoke-BitsDownload -Uri $Uri -Destination $Destination
        Test-DownloadedFile -Path $Destination
        return
    }
    catch {
        Write-Warning ("BITS download failed, retrying with curl.exe. " + $_.Exception.Message)
        Remove-PartialDownload -Path $Destination
    }

    Invoke-CurlDownload -Uri $Uri -Destination $Destination
    Test-DownloadedFile -Path $Destination
}

function Invoke-Main {
    $modelsDir = Get-ModelsDirectory
    $modelUrl = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin"
    $destination = Join-Path $modelsDir "ggml-base.en.bin"

    New-Item -ItemType Directory -Force -Path $modelsDir | Out-Null

    Write-Host "Downloading Whisper model to $destination"
    Save-WhisperModel -Uri $modelUrl -Destination $destination
    Write-Host "Model downloaded to: $destination"
}

if ($MyInvocation.InvocationName -ne ".") {
    Invoke-Main
}
