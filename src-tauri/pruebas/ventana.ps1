param([int]$cmd)
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public class W {
 public delegate bool P(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] public static extern bool EnumWindows(P cb, IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
 [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 public static IntPtr Buscar(uint id) { IntPtr r = IntPtr.Zero; EnumWindows((h,l)=>{ uint p; GetWindowThreadProcessId(h,out p); var sb=new StringBuilder(256); GetWindowText(h,sb,256); if(p==id && sb.ToString().StartsWith("Pandora")){ r=h; return false;} return true; }, IntPtr.Zero); return r; }
}
"@
$id = (Get-Process pandora | Select-Object -First 1).Id
$h = [W]::Buscar([uint32]$id)
[W]::ShowWindow($h, $cmd) | Out-Null
if ($cmd -eq 9) { [W]::SetForegroundWindow($h) | Out-Null }
"hwnd $h"
