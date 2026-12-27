# Проверяем именно содержимое NSIS, в том числе невыбранные секции.
# Запускать после make_setup.ps1 до подписи установщиков (EXE уже подписаны).
param([string]$SevenZip = '7z')
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'editions.ps1')
Test-EditionAssets -WithSetups
if ($SevenZip -eq '7z' -and -not (Get-Command 7z -ErrorAction SilentlyContinue) -and $env:ProgramFiles) {
    $SevenZip = Join-Path $env:ProgramFiles '7-Zip\7z.exe'
}
$temp = Join-Path ([IO.Path]::GetTempPath()) ('pv-archive-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $temp | Out-Null
try {
    foreach ($id in $editions.Keys) {
        $spec = $editions[$id]
        $out = Join-Path $temp $id
        & $SevenZip x -tNSIS -y "-o$out" (Join-Path $dist $spec.Setup) | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "Не удалось распаковать $($spec.Setup)" }
        # NSIS распаковывает payload во временный $Stage на том же диске,
        # а затем CommitFile переносит его в $INSTDIR. 7-Zip не исполняет эти
        # инструкции: для неизвестной пользовательской переменной печатает
        # $_<нулевой порядковый номер>_. Stage после MUI/include — 23 во всех
        # трёх редакциях (makensis -PPO), поэтому ожидаем именно $_23_.
        # Подмена на поиск файлов в произвольной папке скрыла бы ошибку упаковки.
        $stageName = '$_23_'
        $stage = Join-Path $out $stageName
        $placeholderDir = Join-Path $stage $stageName
        $pluginsDir = Join-Path $out '$PLUGINSDIR'
        if (-not (Test-Path -LiteralPath $stage -PathType Container)) {
            $dirs = @(Get-ChildItem -LiteralPath $out -Directory -Force | Select-Object -ExpandProperty Name)
            throw "$($spec.Setup): архиватор должен показать Stage (номер 23) как $stageName; обнаружены каталоги: $($dirs -join ', '). Проверьте представление NSIS в этой версии 7-Zip."
        }
        Write-Host "$($spec.Setup): проверяю псевдокаталог NSIS Stage (номер 23): $stageName"
        $expected = @{
            ($spec.Exe) = Join-Path $dist $spec.Exe
            'ИНСТРУКЦИЯ.md' = Join-Path $project $spec.Manual
        }
        if ($id -ne 'full') {
            $expected[[IO.Path]::ChangeExtension($spec.Exe,'ico')] = Join-Path $project $spec.Icon
        }
        foreach ($name in $expected.Keys) {
            $path = Join-Path $stage $name
            if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
                throw "${id}: в Stage отсутствует обязательный файл $name"
            }
            $actual = Get-FileHash -LiteralPath $path -Algorithm SHA256
            if ($actual.Hash -ne (Get-FileHash -LiteralPath $expected[$name] -Algorithm SHA256).Hash) {
                throw "$id содержит не тот файл $name"
            }
        }
        # WriteUninstaller создаёт обязательный PE здесь же; исходного файла для
        # SHA256 нет. Проверяем точное имя, ненулевой ограниченный размер и MZ.
        $uninstaller = Join-Path $stage 'Evalvium-Uninstall.exe'
        if (-not (Test-Path -LiteralPath $uninstaller -PathType Leaf)) { throw "${id}: в Stage отсутствует деинсталлятор" }
        $uninstallItem = Get-Item -LiteralPath $uninstaller
        if ($uninstallItem.Length -lt 2 -or $uninstallItem.Length -ge 512KB) { throw "${id}: неверный размер деинсталлятора" }
        $uninstallerBytes = [IO.File]::ReadAllBytes($uninstaller)
        if ($uninstallerBytes[0] -ne 77 -or $uninstallerBytes[1] -ne 90) { throw "${id}: деинсталлятор не содержит заголовок MZ" }
        # 7-Zip 26.06 представляет FileOpen создаваемых при установке флагов
        # нулевыми псевдофайлами под Stage/Stage. Это не вложенный payload.
        # Разрешаем только эти четыре имени строго в этом каталоге и только нулевой длины.
        $placeholderNames = @('allusers.flag','new-allusers.flag','new-data.flag','new-mode.flag')
        $pluginNames = @('nsDialogs.dll','System.dll','UserInfo.dll','nsExec.dll','modern-wizard.bmp')
        foreach ($requiredPlugin in 'nsDialogs.dll','System.dll','modern-wizard.bmp') {
            if (-not (Test-Path -LiteralPath (Join-Path $pluginsDir $requiredPlugin) -PathType Leaf)) {
                throw "${id}: отсутствует обязательный файл NSIS $requiredPlugin"
            }
        }
        foreach ($entry in Get-ChildItem -LiteralPath $out -Recurse -File -Force) {
            if ($entry.DirectoryName -eq $stage) {
                if ($expected.ContainsKey($entry.Name) -or $entry.Name -eq 'Evalvium-Uninstall.exe') { continue }
            }
            if ($entry.DirectoryName -eq $placeholderDir -and $entry.Name -in $placeholderNames -and $entry.Length -eq 0) { continue }
            if ($entry.DirectoryName -eq $pluginsDir -and $entry.Name -in $pluginNames -and
                    $entry.Length -gt 0 -and $entry.Length -lt 512KB) { continue }
            throw "В архиве $id есть лишний или недопустимый файл: $entry"
        }
        foreach ($dir in Get-ChildItem -LiteralPath $out -Recurse -Directory -Force) {
            if ($dir.FullName -notin @($stage, $placeholderDir, $pluginsDir)) {
                throw "В архиве $id есть лишний каталог: $dir"
            }
        }
        Write-Host "$($spec.Setup): только $($spec.Exe), его справка, оформление и файлы NSIS; SHA256 payload совпадает"
    }
} finally {
    Remove-Item -LiteralPath $temp -Recurse -Force
}
