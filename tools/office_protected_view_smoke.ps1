# Никаких COM-объектов и запуска приложений: только синтетический контракт клиента.
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../src-tauri/src/engine/office_open_protected.ps1')
foreach ($ext in 'doc','docx','xls','xlsx','ppt','pptx') {
    $synthetic = "C:\Synthetic\Office sample.$ext"
    $window = [pscustomobject]@{ Activated=$false }
    $window | Add-Member ScriptMethod Activate { $this.Activated=$true }
    $views = [pscustomobject]@{ Source=''; Window=$window }
    $views | Add-Member ScriptMethod Open { param($Source) $this.Source=$Source; return $this.Window }
    $application = [pscustomobject]@{ Visible=$false; ProtectedViewWindows=$views }
    Show-EvalviumProtectedOfficeWindow $application $synthetic
    if ($views.Source -cne $synthetic -or !$application.Visible -or !$window.Activated) { throw "No protected window: $ext" }
}
$views = [pscustomobject]@{}
$views | Add-Member ScriptMethod Open { param($Source) throw "Protected View denied" }
$application = [pscustomobject]@{ Visible=$false; ProtectedViewWindows=$views }
$denied=$false
try { Show-EvalviumProtectedOfficeWindow $application 'C:\Synthetic\case.docx' } catch { $denied=$true }
if (!$denied -or $application.Visible) { throw 'Protected View denial was ignored' }
Write-Host 'Office Original: six synthetic Protected View calls and fail-closed refusal passed (no Office launched).'
