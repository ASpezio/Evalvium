# Определения без побочных эффектов. Вызывает Rust после проверки файла и подтверждения.
function Show-EvalviumProtectedOfficeWindow($App, [string]$Source) {
    $protected = $App.ProtectedViewWindows.Open($Source)
    if ($null -eq $protected) { throw 'Protected View unavailable' }
    $App.Visible = $true
    [void]$protected.Activate()
}
function Open-EvalviumOfficeOriginal {
    $ErrorActionPreference = 'Stop'
    $id = @{WINWORD='Word.Application'; EXCEL='Excel.Application'; POWERPNT='PowerPoint.Application'}[$env:EV_OFFICE_APP]
    if (-not $id) { throw 'Unknown Office application' }
    try { $app = [Runtime.InteropServices.Marshal]::GetActiveObject($id) }
    catch { $app = New-Object -ComObject $id }
    Show-EvalviumProtectedOfficeWindow $app $env:EV_OFFICE_SOURCE
}
