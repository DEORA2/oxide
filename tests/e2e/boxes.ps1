# Lists the windows of a program that belong to it alone: class, visible or not, and text.
param([int]$id)
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Boxes {
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32")] static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out int id);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
  public static List<string> Of(int id) {
    var all = new List<string>();
    EnumWindows((h, l) => {
      int p; GetWindowThreadProcessId(h, out p);
      if (p == id) { var c = new StringBuilder(200); var t = new StringBuilder(500); GetClassName(h, c, 200); GetWindowText(h, t, 500); all.Add(c + "|" + IsWindowVisible(h) + "|" + t); }
      return true;
    }, IntPtr.Zero);
    return all;
  }
}
'@
[Console]::OutputEncoding = [Text.Encoding]::UTF8
[Boxes]::Of($id)
