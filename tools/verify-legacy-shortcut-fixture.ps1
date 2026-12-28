# Run only on a fresh isolated Windows runner; no user shortcuts or registry edits.
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or $env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or -not $env:RUNNER_TEMP) { throw 'Windows hosted runner only' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;
using System.Text;

public static class EditionShortcut {
    [ComImport, Guid("00021401-0000-0000-C000-000000000046")]
    class ShellLink {}

    [ComImport, Guid("000214F9-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IShellLinkW {
        [PreserveSig] int GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path,
            int capacity, IntPtr findData, uint flags);
        // Порядок методов в таблице IShellLinkW из shobjidl_core.h.
        void GetIDList(out IntPtr list); void SetIDList(IntPtr list);
        void GetDescription(IntPtr text, int capacity); void SetDescription(IntPtr text);
        void GetWorkingDirectory(IntPtr text, int capacity); void SetWorkingDirectory(IntPtr text);
        void GetArguments(IntPtr text, int capacity); void SetArguments(IntPtr text);
        void GetHotkey(out ushort key); void SetHotkey(ushort key);
        void GetShowCmd(out int show); void SetShowCmd(int show);
        [PreserveSig] int GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder path,
            int capacity, out int index);
        [PreserveSig] int SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string path, int index);
        void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string path, uint reserved);
        void Resolve(IntPtr hwnd, uint flags);
        [PreserveSig] int SetPath([MarshalAs(UnmanagedType.LPWStr)] string path);
    }

    public static void Create(string file, string target, string icon) {
        if (System.IO.File.Exists(file) || !System.IO.File.Exists(target) || !System.IO.File.Exists(icon)) {
            throw new InvalidOperationException("Cannot create new legacy fixture: " + file);
        }
        var link = new ShellLink();
        try {
            var writer = (IShellLinkW)link;
            int pathResult = writer.SetPath(target);
            int iconResult = writer.SetIconLocation(icon, 0);
            if (pathResult != 0 || iconResult != 0) {
                throw new InvalidOperationException(string.Format(
                    "{0}: SetPath 0x{1:X8}, SetIconLocation 0x{2:X8}", file, pathResult, iconResult));
            }
            ((IPersistFile)link).Save(file, true);
        } finally { Marshal.ReleaseComObject(link); }
    }

    public static void Check(string file, string expectedTarget, string expectedIcon) {
        var link = new ShellLink();
        try {
            ((IPersistFile)link).Load(file, 0); // STGM_READ
            var reader = (IShellLinkW)link;
            var target = new StringBuilder(1024);
            var icon = new StringBuilder(1024);
            int index;
            int pathResult = reader.GetPath(target, target.Capacity, IntPtr.Zero, 0);
            int iconResult = reader.GetIconLocation(icon, icon.Capacity, out index);
            if (pathResult != 0 || iconResult != 0 || index != 0 ||
                !string.Equals(target.ToString(), expectedTarget, StringComparison.OrdinalIgnoreCase) ||
                !string.Equals(icon.ToString().Trim('"'), expectedIcon, StringComparison.OrdinalIgnoreCase)) {
                throw new InvalidOperationException(string.Format(
                    "{0}: путь '{1}' (0x{2:X8}), значок '{3},{4}' (0x{5:X8}); ожидались '{6}', '{7},0'",
                    file, target, pathResult, icon, index, iconResult, expectedTarget, expectedIcon));
            }
        } finally { Marshal.ReleaseComObject(link); }
    }
}
'@
$root = Join-Path $env:RUNNER_TEMP ('Evalvium-shortcut-proof-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $root | Out-Null
try {
    $sub = Join-Path $root 'Старая папка программы'
    New-Item -ItemType Directory -Path $sub | Out-Null
    $app = Join-Path $sub 'Проверка заданий.exe'
    Copy-Item -LiteralPath (Join-Path $env:SystemRoot 'System32\cmd.exe') -Destination $app
    $file = Join-Path $root 'Проверка заданий.lnk'
    [EditionShortcut]::Create($file, $app, $app)
    [EditionShortcut]::Check($file, $app, $app)
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw 'Shortcut missing' }
    $before = (Get-FileHash -LiteralPath $file).Hash
    $wrong = $false
    try {
        [EditionShortcut]::Check($file, (Join-Path $sub 'неверный.exe'), $app)
    } catch { $wrong = $true }
    if (-not $wrong) { throw 'Wrong target accepted' }
    if ((Get-FileHash -LiteralPath $file).Hash -ne $before) { throw 'Read-only fixture changed' }
    $collision = $false
    try { [EditionShortcut]::Create($file, $app, $app) } catch { $collision = $true }
    if (-not $collision -or (Get-FileHash -LiteralPath $file).Hash -ne $before) { throw 'Existing fixture overwritten' }
    Write-Host 'Native IShellLinkW: Unicode target, Unicode icon, round trip and rejection: PASS'
} finally { Remove-Item -LiteralPath $root -Force -Recurse }
