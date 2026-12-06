# worldsmith injector: for a launcher with no mods folder (e.g. the CNF build of Larp). Waits for the
# launcher's process and loads worldsmith.dll (beside this script) into it with LoadLibraryW, the way
# a mods folder would. The loader waits for the game image itself (rule 6), so the moment does not
# matter. Started by cnf-larp-inject.cmd; -Process names another launcher's exe (default larp).
param([string]$Process = 'larp', [string]$Dll = (Join-Path $PSScriptRoot 'worldsmith.dll'))
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Dll)) { throw "worldsmith.dll was not found at $Dll" }
$Dll = (Resolve-Path -LiteralPath $Dll).Path
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class WsInject {
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr VirtualAllocEx(IntPtr p, IntPtr a, UIntPtr size, uint type, uint protect);
    [DllImport("kernel32", SetLastError = true)] static extern bool WriteProcessMemory(IntPtr p, IntPtr a, byte[] b, UIntPtr size, out UIntPtr written);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr CreateRemoteThread(IntPtr p, IntPtr attr, UIntPtr stack, IntPtr start, IntPtr arg, uint flags, IntPtr id);
    [DllImport("kernel32", SetLastError = true)] static extern uint WaitForSingleObject(IntPtr h, uint ms);
    [DllImport("kernel32", SetLastError = true)] static extern bool GetExitCodeThread(IntPtr h, out uint code);
    [DllImport("kernel32", SetLastError = true)] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32", CharSet = CharSet.Ansi)] static extern IntPtr GetProcAddress(IntPtr m, string name);
    [DllImport("kernel32", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandleW(string name);
    // Returns null on success, else what failed. kernel32 sits at the same address in every process
    // of a boot, so our LoadLibraryW is theirs.
    public static string Load(int pid, string dll) {
        IntPtr p = OpenProcess(0x043A, false, pid); // CREATE_THREAD | VM_OPERATION | VM_WRITE | VM_READ | QUERY_INFORMATION
        if (p == IntPtr.Zero) return "OpenProcess " + Marshal.GetLastWin32Error();
        try {
            byte[] path = System.Text.Encoding.Unicode.GetBytes(dll + "\0");
            IntPtr mem = VirtualAllocEx(p, IntPtr.Zero, (UIntPtr)path.Length, 0x3000, 0x04);
            if (mem == IntPtr.Zero) return "VirtualAllocEx " + Marshal.GetLastWin32Error();
            UIntPtr n;
            if (!WriteProcessMemory(p, mem, path, (UIntPtr)path.Length, out n)) return "WriteProcessMemory " + Marshal.GetLastWin32Error();
            IntPtr ll = GetProcAddress(GetModuleHandleW("kernel32.dll"), "LoadLibraryW");
            IntPtr t = CreateRemoteThread(p, IntPtr.Zero, UIntPtr.Zero, ll, mem, 0, IntPtr.Zero);
            if (t == IntPtr.Zero) return "CreateRemoteThread " + Marshal.GetLastWin32Error();
            WaitForSingleObject(t, 15000);
            uint code; GetExitCodeThread(t, out code); CloseHandle(t);
            // ponytail: the 4 KB path buffer stays in the target; freeing it is not worth a race.
            return code == 0 ? "LoadLibraryW returned NULL (DLL refused or path unreadable)" : null;
        } finally { CloseHandle(p); }
    }
}
'@
Write-Host "worldsmith: waiting for $Process.exe (start the game now; Ctrl+C to cancel)"
while (-not ($proc = Get-Process -Name $Process -ErrorAction SilentlyContinue | Select-Object -First 1)) { Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 2  # let the new process finish starting up
$err = [WsInject]::Load($proc.Id, $Dll)
if ($err) { Write-Host "worldsmith: could not load into $Process.exe ($($proc.Id)): $err"; exit 1 }
Write-Host "worldsmith: loaded into $Process.exe ($($proc.Id)). Press F8 in game once it is running."
