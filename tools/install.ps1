# Local installer entry point. Production and local installs share NSIS.
param([string]$Source = "", [switch]$Quiet, [switch]$Update, [switch]$Uninstall, [switch]$FromSetup)
$ErrorActionPreference = 'Stop'
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}
. (Join-Path $PSScriptRoot 'editions.ps1')
$key = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\ProverkaZadaniy'
$user = Get-ItemProperty "HKCU:\$key" -ErrorAction SilentlyContinue
$machine = Get-ItemProperty "HKLM:\$key" -ErrorAction SilentlyContinue
if ($user -and $machine) { throw 'Найдены две области установки; обновите нужную штатным установщиком.' }
$registered = if ($user) { $user } else { $machine }
if ($Uninstall) {
    if (!$registered -or $registered.ExecutableName -notin @('Evalvium.exe','Evalvium-Checking.exe','Evalvium-Journal.exe')) {
        throw 'Используйте штатное удаление зарегистрированного приложения в параметрах Windows.'
    }
    $un = Join-Path $registered.InstallLocation 'Evalvium-Uninstall.exe'
    if (!(Test-Path -LiteralPath $un -PathType Leaf)) { throw 'Штатная программа удаления не найдена.' }
    $params = @()
    if ($Quiet) { $params += '/S' }
    if ($machine) { $params += '/ALLUSERS' }
    $launch = @{FilePath=$un;Wait=$true;PassThru=$true}
    if ($params.Count) { $launch.ArgumentList=$params }
    $p = Start-Process @launch
    exit $p.ExitCode
}
if ($registered -and $registered.Edition -in @('journal','checking')) {
    throw 'Для обновления отдельной редакции используйте её установщик. Локальная полная сборка не заменяет её автоматически.'
}
if ($FromSetup) { throw 'Используйте Evalvium-Setup.exe, а не распакованный установщик.' }
if (!$Source) { $Source = $project }
$srcExe = Join-Path $Source 'Evalvium.exe'
if (!(Test-Path -LiteralPath $srcExe -PathType Leaf)) {
    if ((Resolve-Path $Source).Path -ne (Resolve-Path $project).Path) { throw 'Не найден Evalvium.exe.' }
    & (Join-Path $PSScriptRoot 'build.ps1') -NoPause
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
Test-NativeEdition -Id full -Path $srcExe
$v = [Diagnostics.FileVersionInfo]::GetVersionInfo($srcExe)
if ("$($v.FileMajorPart).$($v.FileMinorPart).$($v.FileBuildPart)" -ne $editionVersion) {
    throw 'Найдена старая сборка. Сначала выполните «Собрать.bat».'
}
New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item -LiteralPath $srcExe -Destination (Join-Path $dist $editions.full.Exe) -Force
$nsis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (!$nsis) {
    foreach ($base in @("${env:ProgramFiles(x86)}","$env:ProgramFiles")) {
        if ($base -and (Test-Path "$base\NSIS\makensis.exe")) { $nsis = "$base\NSIS\makensis.exe"; break }
    }
}
if (!$nsis) { throw 'Установите NSIS 3, чтобы собрать штатный установщик Evalvium.' }
$setup = Join-Path $dist $editions.full.Setup
& $nsis '/V2' "/DVERSION=$editionVersion" '/DEDITION=full' (Join-Path $PSScriptRoot 'setup.nsi')
if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $setup -PathType Leaf)) { throw 'Не удалось собрать установщик.' }
$params = @()
if ($Quiet -or $Update) { $params += '/S' }
if ($machine) { $params += '/ALLUSERS' }
if ($registered) { $params += "/D=$($registered.InstallLocation)" }
$launch = @{FilePath=$setup;Wait=$true;PassThru=$true}
if ($params.Count) { $launch.ArgumentList=$params }
if ($machine) { $launch.Verb='RunAs' }
$p = Start-Process @launch
if ($p.ExitCode -ne 0) { exit $p.ExitCode }
if ($Update -and !$machine) {
    $installed = Get-ItemProperty "HKCU:\$key"
    Start-Process (Join-Path $installed.InstallLocation $installed.ExecutableName)
}
exit 0
