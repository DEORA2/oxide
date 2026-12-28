# Lists the visible engine windows directly inside the main window of one process, topmost first: left top width height.
param([int]$ProcId)
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices; using System.Collections.Generic;
public class Stack {
  delegate bool P(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(P p, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref Pt p);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint c);
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  struct R { public int L, T, Rt, B; }
  struct Pt { public int X, Y; }
  static string Name(IntPtr h) { var s = new StringBuilder(99); GetClassName(h, s, 99); return s.ToString(); }
  public static List<string> List(uint id) {
    SetProcessDPIAware();
    var o = new List<string>();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (p != id || Name(h) != "OxideMain" || !IsWindowVisible(h)) return true;
      var at = new Pt(); ClientToScreen(h, ref at);
      for (var c = GetWindow(h, 5); c != IntPtr.Zero; c = GetWindow(c, 2)) {
        if (!Name(c).StartsWith("Chrome_") || !IsWindowVisible(c)) continue;
        R r; GetWindowRect(c, out r);
        o.Add((r.L - at.X) + " " + (r.T - at.Y) + " " + (r.Rt - r.L) + " " + (r.B - r.T));
      }
      return true;
    }, IntPtr.Zero);
    return o;
  }
}
'@
[Stack]::List($ProcId)
