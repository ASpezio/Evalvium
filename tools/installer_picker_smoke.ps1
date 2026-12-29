# Native Windows dialog smoke test on a private desktop. No actual installation,
# registry mutations, profile reads or input sent to the interactive desktop.
param([string]$Nsis = "", [string]$Fixture = "")
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Windows required' }
$dir = Join-Path $env:TEMP ("Evalvium picker — проверка " + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $dir | Out-Null
$exe = Join-Path $dir 'picker-smoke.exe'
$result = Join-Path $dir 'picker-result.txt'
try {
    if ($Fixture) {
        Copy-Item -LiteralPath $Fixture -Destination $exe
    } else {
        if (-not $Nsis) { $Nsis = (Get-Command makensis -ErrorAction SilentlyContinue).Source }
        if (-not $Nsis) {
            $Nsis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
        }
        if (-not (Test-Path -LiteralPath $Nsis -PathType Leaf)) { throw 'NSIS 3 is required' }
        & $Nsis /V2 "/DPICKER_OUT=$exe" (Join-Path $PSScriptRoot 'installer-picker-smoke.nsi')
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $exe)) { throw 'Unable to compile test wizard' }
    }
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
using System.IO;

public static class InstallerPickerSmoke {
    [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CreateDesktop(string n, IntPtr dev, IntPtr dm, uint flags, uint access, IntPtr sa);
    [DllImport("user32.dll", SetLastError=true)] static extern bool SetThreadDesktop(IntPtr d);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr d);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    delegate bool EnumProc(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] static extern bool EnumDesktopWindows(IntPtr d, EnumProc cb, IntPtr p);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr w, EnumProc cb, IntPtr p);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder t, int n);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder t, int n);
    [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
    [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll", SetLastError=true)] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr h, uint code);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
    [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
    struct SI {
        public int cb; public string reserved,desktop,title;
        public int x,y,xsize,ysize,xchars,ychars,fill,flags;
        public short show,cbReserved; public IntPtr reserved2,stdin,stdout,stderr;
    }
    [StructLayout(LayoutKind.Sequential)] struct PI {public IntPtr process,thread; public uint pid,tid;}
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcess(string app, StringBuilder cmd, IntPtr psa, IntPtr tsa,
        bool inherit, uint flags, IntPtr env, string cwd, ref SI si, out PI pi);

    static string Text(IntPtr h) { var s=new StringBuilder(2048); GetWindowText(h,s,s.Capacity); return s.ToString(); }
    [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern IntPtr SendMessageTimeout(IntPtr h,uint msg,IntPtr w,StringBuilder l,uint flags,uint ms,out IntPtr res);
    static string EditText(IntPtr h) {
        var t=new StringBuilder(2048); IntPtr result;
        if(SendMessageTimeout(h,0x000D,(IntPtr)t.Capacity,t,2,2000,out result)==IntPtr.Zero)
            throw new Exception("Unable to read edit control");
        return t.ToString();
    }
    static string Class(IntPtr h) { var s=new StringBuilder(256); GetClassName(h,s,s.Capacity); return s.ToString(); }
    static List<IntPtr> Windows(IntPtr d,uint pid) {
        var list=new List<IntPtr>(); EnumDesktopWindows(d,delegate(IntPtr h,IntPtr p) {
            uint x; GetWindowThreadProcessId(h,out x); if(x==pid) list.Add(h); return true;
        },IntPtr.Zero); return list;
    }
    static List<IntPtr> Children(IntPtr d) {
        var list=new List<IntPtr>(); EnumChildWindows(d,delegate(IntPtr h,IntPtr p) {
            list.Add(h); return true;
        },IntPtr.Zero); return list;
    }
    static IntPtr WaitWindow(IntPtr d,uint pid,Predicate<IntPtr> pred) {
        for(int i=0;i<60;i++) { foreach(var w in Windows(d,pid)) if(pred(w)) return w; Thread.Sleep(200); }
        throw new Exception("Test window did not appear");
    }
    static void Click(IntPtr button) {
        if(button==IntPtr.Zero) throw new Exception("Test button not found");
        if(!PostMessage(GetParent(button),0x111,(IntPtr)GetDlgCtrlID(button),button))
            throw new Exception("Unable to activate test button");
    }
    static IntPtr Find(IntPtr w,string cls,string label) {
        foreach(var c in Children(w)) if(Class(c)==cls && (label==null || Text(c)==label)) return c;
        throw new Exception("Missing fixture control: "+cls+" "+label);
    }
    static string WaitFile(string path) {
        for(int i=0;i<60;i++) {
            if(File.Exists(path)) {
                try { return File.ReadAllText(path); } catch(IOException) {}
            }
            Thread.Sleep(200);
        }
        throw new Exception("The fixture produced no result");
    }
    public static string Run(string dir) {
        string name="EvalviumPickerQA_"+Guid.NewGuid().ToString("N");
        IntPtr d=CreateDesktop(name,IntPtr.Zero,IntPtr.Zero,0,0x1ff,IntPtr.Zero);
        if(d==IntPtr.Zero) throw new Exception("Private test desktop unavailable: "+Marshal.GetLastWin32Error());
        Exception error=null;
        string output=null;
        var worker=new Thread(delegate() {
            PI pi=new PI();
            try {
                if(!SetThreadDesktop(d)) throw new Exception("Cannot enter private test desktop");
                string exe=Path.Combine(dir,"picker-smoke.exe");
                var si=new SI(); si.cb=Marshal.SizeOf(typeof(SI)); si.desktop="WinSta0\\"+name;
                if(!CreateProcess(exe,new StringBuilder("\""+exe+"\""),IntPtr.Zero,IntPtr.Zero,false,
                    0,IntPtr.Zero,dir,ref si,out pi)) throw new Exception("Cannot launch fixture");
                IntPtr main=WaitWindow(d,pi.pid,w=>Text(w).Contains("Evalvium Picker QA"));
                IntPtr edit=Find(main,"Edit",null);
                string original=EditText(edit);
                Click(Find(main,"Button","Browse"));
                IntPtr dlg=WaitWindow(d,pi.pid,w=>Text(w)=="Choose test folder");
                // Modern Common Item Dialog has a filesystem navigation tree.
                bool modern=false;
                foreach(var c in Children(dlg)) if(Class(c)=="NamespaceTreeControl") modern=true;
                if(!modern) throw new Exception("Modern folder chooser did not open");
                string filename=Path.Combine(dir,"picker-result.txt");
                // First cancel: path field must stay unchanged.
                Click(GetDlgItem(dlg,2));
                if(WaitFile(filename)!="" || EditText(edit)!=original) throw new Exception("Cancel changed the path");
                File.Delete(filename);
                // Then select the existing parent of a nonexistent Unicode initial path.
                Click(Find(main,"Button","Browse"));
                dlg=WaitWindow(d,pi.pid,w=>Text(w)=="Choose test folder");
                Click(GetDlgItem(dlg,1));
                string selected=WaitFile(filename);
                if(!string.Equals(selected.TrimEnd('\\'),dir.TrimEnd('\\'),StringComparison.OrdinalIgnoreCase))
                    throw new Exception("Selected "+selected+" instead of the seed's existing parent "+dir);
                if(EditText(edit)!=selected) throw new Exception("Selected path did not populate the input: " + EditText(edit) + " vs " + selected + "");
                output="Native modern folder chooser: selection of Unicode existing parent, cancel and path update passed.";
            } catch(Exception e) {error=e;}
            finally {
                if(pi.process!=IntPtr.Zero) {
                    TerminateProcess(pi.process,0); WaitForSingleObject(pi.process,5000);
                    CloseHandle(pi.process); CloseHandle(pi.thread);
                }
            }
        });
        worker.SetApartmentState(ApartmentState.STA);
        worker.Start(); worker.Join();
        CloseDesktop(d);
        if(error!=null) throw new Exception(error.Message,error);
        return output;
    }
}
'@
    [InstallerPickerSmoke]::Run($dir)
} finally {
    # Only explicitly created disposable files are removed, never user data.
    foreach ($path in @($result,$exe)) {
        if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path -Force }
    }
    if (Test-Path -LiteralPath $dir -PathType Container) { Remove-Item -LiteralPath $dir -ErrorAction SilentlyContinue }
}
