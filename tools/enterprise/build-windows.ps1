# Local packaging only. Does not install, execute or publish an app.
[CmdletBinding()]
param([ValidateSet('full','checking','journal','all')][string]$Edition='all',
      [ValidateSet('portable','msi','all')][string]$Format='all', [switch]$Prebuilt)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '..\editions.ps1')
if (-not $Prebuilt) { Build-Editions }
Test-EditionAssets
$selected=if($Edition -eq 'all'){@('full','checking','journal')}else{@($Edition)}
$out=Join-Path $dist 'enterprise'
New-Item -ItemType Directory -Force $out | Out-Null
if ($Format -in @('msi','all') -and -not (Get-Command wix -ErrorAction SilentlyContinue)) {throw 'Install WiX Toolset v4/v5 CLI first, or select -Format portable.'}
foreach ($id in $selected) {
    $payload=Join-Path $dist $editions[$id].Exe
    $manual=Join-Path $project $editions[$id].Manual
    $icon=Join-Path $project $editions[$id].Icon
    $suffix=$id.Substring(0,1).ToUpperInvariant()+$id.Substring(1)
    if ($Format -in @('portable','all')) {
        $stage=Join-Path $out ('portable-'+[guid]::NewGuid().ToString())
        New-Item -ItemType Directory $stage | Out-Null
        Copy-Item -LiteralPath $payload -Destination (Join-Path $stage $editions[$id].Exe)
        Copy-Item -LiteralPath $manual -Destination (Join-Path $stage 'ИНСТРУКЦИЯ.md')
        Copy-Item -LiteralPath $icon -Destination (Join-Path $stage 'Evalvium.ico')
        [IO.File]::WriteAllText((Join-Path $stage 'evalvium-portable.json'),'{"schema":1,"directory":"PortableData"}',(New-Object Text.UTF8Encoding($false)))
        Copy-Item -LiteralPath (Join-Path $project 'docs\enterprise\portable.md') -Destination (Join-Path $stage 'PORTABLE.md')
        $zip=Join-Path $out "Evalvium-$suffix-Portable-x64.zip"
        Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -Force
        # Newly created staging folder only.
        Remove-Item -LiteralPath $stage -Recurse
        Get-FileHash -Algorithm SHA256 $zip
    }
    if ($Format -in @('msi','all')) {
        $title=if($id -eq 'full'){'Evalvium'}elseif($id -eq 'checking'){'Evalvium — Проверка'}else{'Evalvium — Журнал'}
        $msi=Join-Path $out "Evalvium-$suffix-Managed-x64.msi"
        $flag=Join-Path $PSScriptRoot "msi-managed.txt"
        & wix build (Join-Path $PSScriptRoot 'package.wxs') -arch x64 -d "Title=$title" -d "Exe=$($editions[$id].Exe)" -d "Version=$editionVersion" -d "Payload=$payload" -d "Manual=$manual" -d "Icon=$icon" -d "MsiFlag=$flag" -out $msi
        if ($LASTEXITCODE -ne 0 -or -not(Test-Path -LiteralPath $msi)) {throw "WiX build failed: $id"}
        Get-FileHash -Algorithm SHA256 $msi
    }
}
