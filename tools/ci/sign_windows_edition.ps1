param([Parameter(Mandatory)][ValidateSet("Exe","Setup")][string]$Kind)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_REF -ne 'refs/heads/main' -or $env:GITHUB_EVENT_NAME -notin 'push','workflow_dispatch') { throw 'Только защищённый выпуск main' }
if (-not $env:SIGN_PFX_BASE64 -and -not $env:SIGN_PFX_PASSWORD) { Write-Host "Authenticode не настроен: $Kind для ручной установки."; return }
if (-not $env:SIGN_PFX_BASE64 -or -not $env:SIGN_PFX_PASSWORD) { throw 'Настроена только часть пары Authenticode' }
. (Join-Path $PSScriptRoot '../editions.ps1')
$helper = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $helper) { throw 'signtool.exe не найден' }
$pfx = Join-Path $env:RUNNER_TEMP ([guid]::NewGuid().ToString()+'.pfx')
try {
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:SIGN_PFX_BASE64))
    Remove-Item Env:SIGN_PFX_BASE64
    foreach ($edition in $editions.Values) {
        $path = Join-Path $dist $edition[$Kind]
        & $helper.FullName sign /f $pfx /p $env:SIGN_PFX_PASSWORD /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $path
        if ($LASTEXITCODE) { throw "signtool ($path): $LASTEXITCODE" }
        & $helper.FullName verify /pa $path
        if ($LASTEXITCODE) { throw "Authenticode не подтверждён: $path" }
    }
} finally {
    Remove-Item -LiteralPath $pfx -Force -ErrorAction SilentlyContinue
}
