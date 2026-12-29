# Sends one key without modifiers to the page on screen of a program, without touching the real keyboard. It can be
# told which window, as windows.ps1 lists them.
param([int]$id, [int]$vk, [long]$window = 0)
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class Press {
  delegate bool Each(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] struct Rect { public int l, t, r, b; }
  [DllImport("user32")] static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32")] static extern bool EnumChildWindows(IntPtr h, Each f, IntPtr l);
  [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out int id);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32")] static extern bool GetClientRect(IntPtr h, out Rect r);
  [DllImport("user32")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  static string Name(IntPtr h) { var s = new StringBuilder(200); GetClassName(h, s, 200); return s.ToString(); }
  public static string Key(int id, int vk, long window) {
    IntPtr best = IntPtr.Zero; long most = 0;
    EnumWindows((h, l) => {
      int p; GetWindowThreadProcessId(h, out p);
      if (p == id && Name(h) == "OxideMain" && (window == 0 || window == (long)h)) EnumChildWindows(h, (c, l2) => {
        Rect r; GetClientRect(c, out r); long size = (long)r.r * r.b;
        if (Name(c) == "Chrome_WidgetWin_1" && IsWindowVisible(c) && size > most) { best = c; most = size; }
        return true;
      }, IntPtr.Zero);
      return true;
    }, IntPtr.Zero);
    PostMessage(best, 0x100, (IntPtr)vk, (IntPtr)1);
    PostMessage(best, 0x101, (IntPtr)vk, (IntPtr)(unchecked((int)0xC0000001)));
    return best + " " + most;
  }
}
'@
[Press]::Key($id, $vk, $window)
