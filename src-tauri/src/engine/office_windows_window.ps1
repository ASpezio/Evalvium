# Capture one already-open, saved Office window. No process start, file open
# in Office, document export or screen/desktop capture. Fail closed on ambiguity.
$ErrorActionPreference='Stop'
try {
  $src=[IO.Path]::GetFullPath($env:EV_OFFICE_SOURCE)
  $kind=$env:EV_OFFICE_KIND
  $prog=@{doc='Word.Application';ppt='PowerPoint.Application';xls='Excel.Application'}[$kind]
  $exe=@{doc='WINWORD';ppt='POWERPNT';xls='EXCEL'}[$kind]
  if (-not $prog) {exit 21}
  $app=[Runtime.InteropServices.Marshal]::GetActiveObject($prog)
  Add-Type -AssemblyName System.Drawing
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class EvWindow {
  [StructLayout(LayoutKind.Sequential)] public struct Rect {public int Left,Top,Right,Bottom;}
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h,out Rect r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h,uint flag);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint id);
}
'@
  function CurrentWindow {
    if($app.Windows.Count -ne 1 -or $app.ProtectedViewWindows.Count -gt 0){throw 'Ambiguous or protected'}
    $doc=switch($kind){doc {$app.ActiveDocument} ppt {$app.ActivePresentation} xls {$app.ActiveWorkbook}}
    if($null -eq $doc -or -not $doc.Saved -or -not [string]::Equals([IO.Path]::GetFullPath($doc.FullName),$src,[StringComparison]::OrdinalIgnoreCase)){throw 'Not this saved document'}
    $h=[EvWindow]::GetAncestor([intptr][long]$app.ActiveWindow.Hwnd,2)
    if($h -eq [intptr]::Zero -or [EvWindow]::IsIconic($h) -or -not [EvWindow]::IsWindowVisible($h)){throw 'Window unavailable'}
    [uint32]$owner=0
    [void][EvWindow]::GetWindowThreadProcessId($h,[ref]$owner)
    if((Get-Process -Id $owner).ProcessName -ne $exe){throw 'Wrong window owner'}
    return $h
  }
  $h=CurrentWindow
  if((Get-FileHash -LiteralPath $src -Algorithm SHA256).Hash -ne $env:EV_OFFICE_HASH){exit 22}
  $rect=New-Object 'EvWindow+Rect'
  if(-not [EvWindow]::GetWindowRect($h,[ref]$rect)){exit 23}
  $w=$rect.Right-$rect.Left; $height=$rect.Bottom-$rect.Top
  if($w -le 0 -or $height -le 0 -or $w -gt 10000 -or $height -gt 10000 -or ([long]$w*$height) -gt 32000000){exit 23}
  $bitmap=New-Object Drawing.Bitmap($w,$height)
  try {
    $gfx=[Drawing.Graphics]::FromImage($bitmap)
    try {$dc=$gfx.GetHdc();try {if(-not [EvWindow]::PrintWindow($h,$dc,2)){throw 'Window not captured'}}finally{$gfx.ReleaseHdc($dc)}}finally{$gfx.Dispose()}
    if((CurrentWindow) -ne $h -or (Get-FileHash -LiteralPath $src -Algorithm SHA256).Hash -ne $env:EV_OFFICE_HASH){exit 22}
    $bitmap.Save($env:EV_OFFICE_OUT,[Drawing.Imaging.ImageFormat]::Png)
  } finally {$bitmap.Dispose()}
  exit 0
}catch{exit 24}
