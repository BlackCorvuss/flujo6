param($id,$png)
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;using System.Runtime.InteropServices;
public class V{[DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr h,IntPtr d,uint f);[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out R r);public struct R{public int a,b,c,d;}
[DllImport("user32.dll")]public static extern bool SetProcessDPIAware();}
'@
[void][V]::SetProcessDPIAware()
$p=Get-Process -Id $id; $h=$p.MainWindowHandle; $r=New-Object V+R; [void][V]::GetWindowRect($h,[ref]$r)
"titulo: $($p.MainWindowTitle) tam: $($r.c-$r.a)x$($r.d-$r.b)"
$b=New-Object Drawing.Bitmap ($r.c-$r.a),($r.d-$r.b); $g=[Drawing.Graphics]::FromImage($b); $d=$g.GetHdc(); [void][V]::PrintWindow($h,$d,2); $g.ReleaseHdc($d); $b.Save($png)
