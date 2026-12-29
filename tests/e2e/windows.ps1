# Lists the browser windows of a process in screen pixels: left, top, width, height, number of screens, handle, 1 if it is in front.
param([int]$id)
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class Wins {
  delegate bool Each(IntPtr h, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] struct Rect { public int l, t, r, b; }
  [DllImport("user32")] static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out int id);
  [DllImport("user32", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32")] static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32")] static extern int GetSystemMetrics(int n);
  [DllImport("user32")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32")] static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  public static void All(int id) {
    SetProcessDpiAwarenessContext((IntPtr)(-4));
    EnumWindows((h, l) => {
      int p; GetWindowThreadProcessId(h, out p);
      var s = new StringBuilder(200); GetClassName(h, s, 200);
      if (p == id && s.ToString() == "OxideMain" && IsWindowVisible(h)) {
        Rect r; GetWindowRect(h, out r);
        Console.WriteLine("{0} {1} {2} {3} {4} {5} {6}", r.l, r.t, r.r - r.l, r.b - r.t, GetSystemMetrics(80), (long)h, h == GetForegroundWindow() ? 1 : 0);
      }
      return true;
    }, IntPtr.Zero);
  }
}
'@
[Wins]::All($id)
