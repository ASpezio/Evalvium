# Passive fixed-format export of the exact already-open, saved Office document.
$ErrorActionPreference = 'Stop'
try {
    $source=[IO.Path]::GetFullPath($env:EV_OFFICE_SOURCE)
    $kind=$env:EV_OFFICE_KIND
    $id=if ($kind -eq 'docx') { 'Word.Application' } elseif ($kind -eq 'xlsx') { 'Excel.Application' } else { exit 21 }
    $app=[Runtime.InteropServices.Marshal]::GetActiveObject($id)
    if ($null -eq $app -or $null -ne $app.ActiveProtectedViewWindow) { exit 21 }
    $doc=if ($kind -eq 'docx') { $app.ActiveDocument } else { $app.ActiveWorkbook }
    function Assert-Current {
        if ($null -eq $doc -or -not $doc.Saved -or -not [string]::Equals([IO.Path]::GetFullPath($doc.FullName),$source,[StringComparison]::OrdinalIgnoreCase)) { exit 22 }
    }
    Assert-Current
    $f=[IO.File]::Open($source,[IO.FileMode]::Open,[IO.FileAccess]::Read,[IO.FileShare]::ReadWrite)
    try {
        $hash=[Security.Cryptography.SHA256]::Create()
        function Assert-Hash {
            $f.Position=0
            if (([BitConverter]::ToString($hash.ComputeHash($f))).Replace('-','').ToLowerInvariant() -ne $env:EV_OFFICE_HASH) { exit 22 }
        }
        try {
            Assert-Hash
            if ($kind -eq 'docx') {
                # Printing can update fields/links. Do not change global Word options.
                if ($app.Options.UpdateFieldsAtPrint -or $app.Options.UpdateLinksAtPrint) { exit 23 }
                $doc.ExportAsFixedFormat($env:EV_OFFICE_OUT,17,$false)
            } else {
                if ($doc.Connections.Count -ne 0) { exit 23 }
                $doc.ExportAsFixedFormat(0,$env:EV_OFFICE_OUT,0,$false,$false,[Type]::Missing,[Type]::Missing,$false)
            }
            Assert-Current
            Assert-Hash
        } finally { $hash.Dispose() }
    } finally { $f.Dispose() }
    exit 0
} catch { exit 24 }
