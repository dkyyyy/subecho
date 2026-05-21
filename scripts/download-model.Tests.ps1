Describe "download-model.ps1" {
    BeforeEach {
        $script:originalAppData = $env:APPDATA
        $script:testAppData = Join-Path $TestDrive "AppData"
        New-Item -ItemType Directory -Force -Path $script:testAppData | Out-Null
        $env:APPDATA = $script:testAppData

        $global:bitsCalls = 0
        $global:curlCalls = 0
        $global:iwrCalls = 0

        Set-Item -Path Function:\Start-BitsTransfer -Value {
            param(
                [string]$Source,
                [string]$Destination
            )

            $global:bitsCalls++
            throw "BITS failed"
        }

        Set-Item -Path Function:\Invoke-WebRequest -Value {
            param()

            $global:iwrCalls++
            throw "Invoke-WebRequest should not be used here"
        }

        Set-Item -Path Function:\curl.exe -Value {
            param([Parameter(ValueFromRemainingArguments = $true)] $RemainingArguments)

            $global:curlCalls++
            $outputIndex = [Array]::IndexOf($RemainingArguments, "--output")
            $destination = $RemainingArguments[$outputIndex + 1]
            Set-Content -LiteralPath $destination -Value "fake model payload" -NoNewline
        }
    }

    AfterEach {
        $env:APPDATA = $script:originalAppData
        Remove-Item -Path Function:\Start-BitsTransfer -ErrorAction SilentlyContinue
        Remove-Item -Path Function:\Invoke-WebRequest -ErrorAction SilentlyContinue
        Remove-Item -Path Function:\curl.exe -ErrorAction SilentlyContinue
        Remove-Variable -Name bitsCalls -Scope Global -ErrorAction SilentlyContinue
        Remove-Variable -Name curlCalls -Scope Global -ErrorAction SilentlyContinue
        Remove-Variable -Name iwrCalls -Scope Global -ErrorAction SilentlyContinue
    }

    It "falls back to curl when BITS fails" {
        & "$PSScriptRoot\download-model.ps1"

        $destination = Join-Path $env:APPDATA "SubEcho\models\ggml-base.en.bin"
        Test-Path -LiteralPath $destination | Should Be $true
        (Get-Content -LiteralPath $destination -Raw) | Should Be "fake model payload"
        $global:bitsCalls | Should Be 1
        $global:curlCalls | Should Be 1
        $global:iwrCalls | Should Be 0
    }

    It "retries with curl when BITS leaves an empty file" {
        Set-Item -Path Function:\Start-BitsTransfer -Value {
            param(
                [string]$Source,
                [string]$Destination
            )

            $global:bitsCalls++
            New-Item -ItemType File -Force -Path $Destination | Out-Null
        }

        & "$PSScriptRoot\download-model.ps1"

        $destination = Join-Path $env:APPDATA "SubEcho\models\ggml-base.en.bin"
        Test-Path -LiteralPath $destination | Should Be $true
        (Get-Content -LiteralPath $destination -Raw) | Should Be "fake model payload"
        $global:bitsCalls | Should Be 1
        $global:curlCalls | Should Be 1
        $global:iwrCalls | Should Be 0
    }
}
