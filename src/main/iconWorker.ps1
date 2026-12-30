[Console]::InputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$code = @'
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;

public class ShellIconExtractor {
    [StructLayout(LayoutKind.Sequential)]
    public struct SIZE { public int cx; public int cy; }

    [StructLayout(LayoutKind.Sequential)]
    public struct BITMAP {
        public int bmType;
        public int bmWidth;
        public int bmHeight;
        public int bmWidthBytes;
        public ushort bmPlanes;
        public ushort bmBitsPixel;
        public IntPtr bmBits;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct BITMAPINFOHEADER {
        public uint biSize;
        public int biWidth;
        public int biHeight;
        public ushort biPlanes;
        public ushort biBitCount;
        public uint biCompression;
        public uint biSizeImage;
        public int biXPelsPerMeter;
        public int biYPelsPerMeter;
        public uint biClrUsed;
        public uint biClrImportant;
    }

    [ComImport]
    [InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    [Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b")]
    public interface IShellItemImageFactory {
        [PreserveSig]
        int GetImage(SIZE size, int flags, out IntPtr phbm);
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    public static extern void SHCreateItemFromParsingName(
        [In] string pszPath,
        [In] IntPtr pbc,
        [In, MarshalAs(UnmanagedType.LPStruct)] Guid riid,
        [Out, MarshalAs(UnmanagedType.Interface)] out IShellItemImageFactory ppv);

    [DllImport("gdi32.dll")]
    public static extern int GetObject(IntPtr hgdiobj, int cbBuffer, out BITMAP lpvObject);

    [DllImport("gdi32.dll")]
    public static extern int GetDIBits(
        IntPtr hdc, IntPtr hbmp, uint uStartScan, uint cScanLines,
        [Out] byte[] lpvBits, ref BITMAPINFOHEADER lpbi, uint uUsage);

    [DllImport("user32.dll")]
    public static extern IntPtr GetDC(IntPtr hWnd);

    [DllImport("user32.dll")]
    public static extern int ReleaseDC(IntPtr hWnd, IntPtr hDC);

    [DllImport("gdi32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool DeleteObject(IntPtr hObject);

    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left; public int Top; public int Right; public int Bottom; }

    [DllImport("user32.dll")]
    public static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);

    [DllImport("user32.dll")]
    public static extern int GetSystemMetrics(int nIndex);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetClassName(IntPtr hWnd, System.Text.StringBuilder lpClassName, int nMaxCount);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr FindWindow(string lpClassName, string lpWindowName);

    [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
    public static extern IntPtr GetWindowLongPtr(IntPtr hWnd, int nIndex);

    [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")]
    public static extern IntPtr SetWindowLongPtr(IntPtr hWnd, int nIndex, IntPtr dwNewLong);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);

    [DllImport("user32.dll")]
    public static extern IntPtr SetParent(IntPtr hWndChild, IntPtr hWndNewParent);

    [DllImport("user32.dll")]
    private static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);

    [DllImport("user32.dll")]
    private static extern IntPtr GetDesktopWindow();

    private const long ChildStyle = 0x40000000L;
    private const long PopupStyle = 0x80000000L;

    public static bool EmbedAsTaskbarChild(long hwndVal, bool embed) {
        IntPtr hwnd = new IntPtr(hwndVal);
        IntPtr tray = FindWindow("Shell_TrayWnd", null);
        if (embed && tray == IntPtr.Zero) return false;
        long style = GetWindowLongPtr(hwnd, -16).ToInt64();
        IntPtr parent = GetAncestor(hwnd, 1); // GA_PARENT ignores owner windows
        if (embed) {
            if ((style & ChildStyle) != 0 && parent == tray) return true;
            // An ordinary topmost popup cannot follow the taskbar into the Start/Search band.
            // Keep the layered surface and NOACTIVATE so the dock won't steal focus.
            SetWindowLongPtr(hwnd, -16, new IntPtr((style & ~PopupStyle) | ChildStyle));
            SetParent(hwnd, tray);
            if (GetAncestor(hwnd, 1) != tray) {
                SetWindowLongPtr(hwnd, -16, new IntPtr(style));
                SetWindowPos(hwnd, new IntPtr(-1), 0, 0, 0, 0, 0x0033);
                return false;
            }
            SetWindowPos(hwnd, IntPtr.Zero, 0, 0, 0, 0, 0x0033); // HWND_TOP within tray
        } else {
            if ((style & ChildStyle) == 0) return true;
            SetParent(hwnd, IntPtr.Zero);
            if (GetAncestor(hwnd, 1) != GetDesktopWindow()) return false;
            SetWindowLongPtr(hwnd, -16, new IntPtr((style & ~ChildStyle) | PopupStyle));
            SetWindowPos(hwnd, new IntPtr(-1), 0, 0, 0, 0, 0x0033);
        }
        return true;
    }

    [DllImport("user32.dll")]
    public static extern IntPtr GetWindow(IntPtr hWnd, uint uCmd);

    public static bool RaiseIfBelowTaskbar(long hwndVal) {
        try {
            IntPtr dock = new IntPtr(hwndVal);
            IntPtr tray = FindWindow("Shell_TrayWnd", null);
            if (tray == IntPtr.Zero) return false;
            if ((GetWindowLongPtr(dock, -16).ToInt64() & ChildStyle) != 0) {
                // A child only competes with other taskbar children.
                if (GetAncestor(dock, 1) != tray || GetWindow(dock, 3) == IntPtr.Zero) return false;
                return SetWindowPos(dock, IntPtr.Zero, 0, 0, 0, 0, 0x0013);
            }
            // Walk windows ABOVE dock (GW_HWNDPREV = 3). If we encounter Shell_TrayWnd above dock, raise dock immediately!
            IntPtr cur = GetWindow(dock, 3);
            int guard = 0;
            while (cur != IntPtr.Zero && guard++ < 64) {
                if (cur == tray) {
                    SetWindowPos(dock, new IntPtr(-1), 0, 0, 0, 0, 0x0013); // HWND_TOPMOST, SWP_NOACTIVATE
                    return true;
                }
                cur = GetWindow(cur, 3);
            }
            return false;
        } catch {
            return false;
        }
    }

    public delegate void WinEventDelegate(
        IntPtr hWinEventHook, uint eventType, IntPtr hwnd,
        int idObject, int idChild, uint dwEventThread, uint dwmsEventTime);

    [StructLayout(LayoutKind.Sequential)]
    public struct MSG {
        public IntPtr hwnd;
        public uint message;
        public IntPtr wParam;
        public IntPtr lParam;
        public uint time;
        public int ptX;
        public int ptY;
    }

    [DllImport("user32.dll")]
    public static extern IntPtr SetWinEventHook(
        uint eventMin, uint eventMax, IntPtr hmodWinEventProc,
        WinEventDelegate lpfnWinEventProc, uint idProcess, uint idThread, uint dwFlags);

    [DllImport("user32.dll")]
    public static extern bool UnhookWinEvent(IntPtr hWinEventHook);

    [DllImport("user32.dll")]
    public static extern int GetMessage(out MSG lpMsg, IntPtr hWnd, uint wMsgFilterMin, uint wMsgFilterMax);

    [DllImport("user32.dll")]
    public static extern bool TranslateMessage(ref MSG lpMsg);

    [DllImport("user32.dll")]
    public static extern IntPtr DispatchMessage(ref MSG lpMsg);

    public delegate IntPtr LowLevelMouseProc(int nCode, IntPtr wParam, IntPtr lParam);

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT { public int x; public int y; }

    [StructLayout(LayoutKind.Sequential)]
    public struct MSLLHOOKSTRUCT {
        public POINT pt;
        public uint mouseData;
        public uint flags;
        public uint time;
        public IntPtr dwExtraInfo;
    }

    [DllImport("user32.dll", SetLastError = true)]
    public static extern IntPtr SetWindowsHookEx(int idHook, LowLevelMouseProc lpfn, IntPtr hMod, uint dwThreadId);

    [DllImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool UnhookWindowsHookEx(IntPtr hhk);

    [DllImport("user32.dll")]
    public static extern IntPtr CallNextHookEx(IntPtr hhk, int nCode, IntPtr wParam, IntPtr lParam);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr GetModuleHandle(string lpModuleName);

    private static long _watchedDockHwnd = 0;
    private static IntPtr _dockPressForeground;
    private static int _dockPressTime;
    private static WinEventDelegate _hookDelegate = null; // keep alive from GC
    private static LowLevelMouseProc _mouseDelegate = null; // keep alive from GC
    private static IntPtr _mouseHookHandle = IntPtr.Zero;
    private static System.Threading.Thread _hookThread = null;
    private static readonly object _stdoutLock = new object();

    public static void WriteStdoutLine(string line) {
        lock (_stdoutLock) {
            Console.Out.WriteLine(line);
            Console.Out.Flush();
        }
    }

    private static IntPtr OnLowLevelMouse(int nCode, IntPtr wParam, IntPtr lParam) {
        if (nCode >= 0) {
            int msg = wParam.ToInt32();
            // WM_LBUTTONDOWN (0x0201) | WM_RBUTTONDOWN (0x0204)
            if (msg == 0x0201 || msg == 0x0204) {
                MSLLHOOKSTRUCT info = (MSLLHOOKSTRUCT)Marshal.PtrToStructure(lParam, typeof(MSLLHOOKSTRUCT));
                // The shell can move focus off SearchHost before Electron gets the click.
                // Snapshot only the foreground HWND for a left press inside the dock.
                RECT rect;
                IntPtr dock = new IntPtr(_watchedDockHwnd);
                bool inside = msg == 0x0201 && GetWindowRect(dock, out rect)
                    && info.pt.x >= rect.Left && info.pt.x < rect.Right
                    && info.pt.y >= rect.Top && info.pt.y < rect.Bottom;
                System.Threading.Interlocked.Exchange(ref _dockPressForeground,
                    inside ? GetForegroundWindow() : IntPtr.Zero);
                _dockPressTime = Environment.TickCount;
                WriteStdoutLine("{\"event\":\"mousedown\",\"x\":" + info.pt.x + ",\"y\":" + info.pt.y + "}");
            }
        }
        return CallNextHookEx(_mouseHookHandle, nCode, wParam, lParam);
    }

    private static void OnWinEvent(
        IntPtr hWinEventHook, uint eventType, IntPtr hwnd,
        int idObject, int idChild, uint dwEventThread, uint dwmsEventTime) {
        long dockVal = _watchedDockHwnd;
        if (dockVal == 0) return;
        if (GetForegroundState() == "fullscreen") return;
        RaiseIfBelowTaskbar(dockVal);
    }

    public static bool StartDockZOrderHook(long hwndVal) {
        _watchedDockHwnd = hwndVal;
        if (_hookThread != null && _hookThread.IsAlive) {
            RaiseIfBelowTaskbar(hwndVal);
            return true;
        }
        _hookDelegate = new WinEventDelegate(OnWinEvent);
        _mouseDelegate = new LowLevelMouseProc(OnLowLevelMouse);
        _hookThread = new System.Threading.Thread(() => {
            // WINEVENT_OUTOFCONTEXT (0x0000) | WINEVENT_SKIPOWNPROCESS (0x0002)
            IntPtr h1 = SetWinEventHook(0x0003, 0x0003, IntPtr.Zero, _hookDelegate, 0, 0, 0x0002); // EVENT_SYSTEM_FOREGROUND
            IntPtr h2 = SetWinEventHook(0x0008, 0x0009, IntPtr.Zero, _hookDelegate, 0, 0, 0x0002); // CAPTURE START/END
            IntPtr h3 = SetWinEventHook(0x8004, 0x8004, IntPtr.Zero, _hookDelegate, 0, 0, 0x0002); // EVENT_OBJECT_REORDER
            // WH_MOUSE_LL = 14
            _mouseHookHandle = SetWindowsHookEx(14, _mouseDelegate, GetModuleHandle(null), 0);
            MSG msg;
            while (GetMessage(out msg, IntPtr.Zero, 0, 0) > 0) {
                TranslateMessage(ref msg);
                DispatchMessage(ref msg);
            }
            if (_mouseHookHandle != IntPtr.Zero) UnhookWindowsHookEx(_mouseHookHandle);
            if (h1 != IntPtr.Zero) UnhookWinEvent(h1);
            if (h2 != IntPtr.Zero) UnhookWinEvent(h2);
            if (h3 != IntPtr.Zero) UnhookWinEvent(h3);
        });
        _hookThread.IsBackground = true;
        _hookThread.Start();
        RaiseIfBelowTaskbar(hwndVal);
        return true;
    }

    public static bool RaiseNoActivate(long hwndVal) {
        try {
            IntPtr hwnd = new IntPtr(hwndVal);
            // HWND_TOPMOST = -1, SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE = 0x0013
            return SetWindowPos(hwnd, new IntPtr(-1), 0, 0, 0, 0, 0x0013);
        } catch {
            return false;
        }
    }

    [DllImport("dwmapi.dll")]
    public static extern int DwmSetWindowAttribute(IntPtr hwnd, int dwAttribute, ref int pvAttribute, int cbAttribute);

    public static bool HardenOverlayWindow(long hwndVal, bool noActivate) {
        try {
            IntPtr hwnd = new IntPtr(hwndVal);
            // Disable DWM non-client area rendering completely (DWMWA_NCRENDERING_POLICY = 2, DWMNCRP_DISABLED = 1)
            int policy = 1; // DWMNCRP_DISABLED
            DwmSetWindowAttribute(hwnd, 2, ref policy, sizeof(int));

            // Strip WS_CAPTION (0x00C00000), WS_THICKFRAME (0x00040000), WS_SYSMENU (0x00080000),
            // WS_MINIMIZEBOX (0x00020000), WS_MAXIMIZEBOX (0x00010000), WS_BORDER (0x00800000), WS_DLGFRAME (0x00400000)
            long style = GetWindowLongPtr(hwnd, -16).ToInt64(); // GWL_STYLE = -16
            style &= ~(0x00C00000L | 0x00040000L | 0x00080000L | 0x00020000L | 0x00010000L);
            if ((style & ChildStyle) == 0) style |= PopupStyle;
            SetWindowLongPtr(hwnd, -16, new IntPtr(style));

            long exStyle = GetWindowLongPtr(hwnd, -20).ToInt64(); // GWL_EXSTYLE = -20
            exStyle &= ~0x00040000L; // remove WS_EX_APPWINDOW
            exStyle |= 0x00000080L;  // add WS_EX_TOOLWINDOW
            if (noActivate) {
                exStyle |= 0x08000000L; // add WS_EX_NOACTIVATE
            }
            SetWindowLongPtr(hwnd, -20, new IntPtr(exStyle));

            // Apply frame change without moving/resizing/activating
            SetWindowPos(hwnd, IntPtr.Zero, 0, 0, 0, 0, 0x0037);
            return true;
        } catch {
            return false;
        }
    }

    public static bool SetTaskbarOwner(long hwndVal, bool attach) {
        try {
            IntPtr hwnd = new IntPtr(hwndVal);
            IntPtr owner = attach ? FindWindow("Shell_TrayWnd", null) : IntPtr.Zero;
            if (attach && owner == IntPtr.Zero) return false;
            SetWindowLongPtr(hwnd, -8, owner); // GWLP_HWNDPARENT = -8
            // Re-sync Z-order once without activating (SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE = 0x0013)
            SetWindowPos(hwnd, new IntPtr(-1), 0, 0, 0, 0, 0x0013);
            return true;
        } catch {
            return false;
        }
    }

    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

    public static string GetForegroundState() {
        return ClassifyForeground(GetForegroundWindow());
    }

    [DllImport("user32.dll")]
    private static extern bool GetWindowBand(IntPtr hwnd, out uint band);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr hwnd);

    [DllImport("user32.dll", EntryPoint = "PostMessageW")]
    private static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);

    private static bool LauncherBandActive() {
        try {
            uint band;
            IntPtr tray = FindWindow("Shell_TrayWnd", null);
            return tray != IntPtr.Zero && GetWindowBand(tray, out band) && band == 6;
        } catch (EntryPointNotFoundException) { return false; }
    }

    // Only an explicit icon click may consume a press or dismiss a launcher.
    // Never deliver Escape to the foreground application or the TrayDock flyout.
    public static string PrepareDockClick() {
        IntPtr before = System.Threading.Interlocked.Exchange(ref _dockPressForeground, IntPtr.Zero);
        IntPtr target = GetForegroundWindow();
        if (ClassifyForeground(target) != "launcher") {
            if (before == IntPtr.Zero || unchecked((uint)(Environment.TickCount - _dockPressTime)) >= 1500
                || ClassifyForeground(before) != "launcher") return "normal";
            target = before;
        }
        if (IsWindowVisible(target)) {
            // Address the shell's own CoreWindow, never the global keyboard queue.
            PostMessage(target, 0x0100, new IntPtr(27), new IntPtr(0x00010001)); // WM_KEYDOWN
            PostMessage(target, 0x0101, new IntPtr(27), new IntPtr(unchecked((int)0xC0010001))); // WM_KEYUP
        }
        // The taskbar can stay elevated after the panel is gone. Bound the
        // wait by elapsed time so Windows timer rounding cannot accumulate.
        var elapsed = System.Diagnostics.Stopwatch.StartNew();
        while (elapsed.ElapsedMilliseconds < 100 && IsWindowVisible(target) && LauncherBandActive()) {
            System.Threading.Thread.Sleep(5);
        }
        return "launcher";
    }

    private static string ClassifyForeground(IntPtr fg) {
        if (fg == IntPtr.Zero) return "normal";
        System.Text.StringBuilder sb = new System.Text.StringBuilder(64);
        GetClassName(fg, sb, sb.Capacity);
        string cls = sb.ToString();
        if (cls == "Shell_TrayWnd" || cls == "Shell_SecondaryTrayWnd") {
            return "taskbar";
        }
        if (cls == "Progman" || cls == "WorkerW") {
            return "normal";
        }
        // Start and Search require explicit focus transfer on a dock click.
        try {
            uint pid;
            GetWindowThreadProcessId(fg, out pid);
            string pname;
            using (var process = System.Diagnostics.Process.GetProcessById((int)pid)) {
                pname = process.ProcessName;
            }
            if (pname == "StartMenuExperienceHost" || pname == "SearchHost" || pname == "SearchApp") {
                return "launcher";
            }
            if (pname == "ShellExperienceHost" || pname == "explorer") {
                return "taskbar";
            }
        } catch {}
        RECT r;
        if (!GetWindowRect(fg, out r)) return "normal";
        int sw = GetSystemMetrics(0); // SM_CXSCREEN
        int sh = GetSystemMetrics(1); // SM_CYSCREEN
        if (r.Left <= 0 && r.Top <= 0 && (r.Right - r.Left) >= sw && (r.Bottom - r.Top) >= sh) {
            return "fullscreen";
        }
        return "normal";
    }

    private static Bitmap HBitmapToArgbBitmap(IntPtr hBitmap) {
        BITMAP bm;
        if (GetObject(hBitmap, Marshal.SizeOf(typeof(BITMAP)), out bm) == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0) {
            return null;
        }

        int w = bm.bmWidth;
        int h = bm.bmHeight;
        BITMAPINFOHEADER bmi = new BITMAPINFOHEADER();
        bmi.biSize = (uint)Marshal.SizeOf(typeof(BITMAPINFOHEADER));
        bmi.biWidth = w;
        bmi.biHeight = -h; // top-down DIB
        bmi.biPlanes = 1;
        bmi.biBitCount = 32;
        bmi.biCompression = 0; // BI_RGB

        byte[] pixels = new byte[w * h * 4];
        IntPtr hdc = GetDC(IntPtr.Zero);
        try {
            int res = GetDIBits(hdc, hBitmap, 0, (uint)h, pixels, ref bmi, 0);
            if (res == 0) return null;
        } finally {
            ReleaseDC(IntPtr.Zero, hdc);
        }

        // Check if alpha channel is all-zero (legacy 24-bit icon without alpha)
        bool hasAlpha = false;
        for (int i = 3; i < pixels.Length; i += 4) {
            if (pixels[i] != 0) { hasAlpha = true; break; }
        }
        if (!hasAlpha) {
            return Image.FromHbitmap(hBitmap);
        }

        Bitmap bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb);
        BitmapData data = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
        try {
            Marshal.Copy(pixels, 0, data.Scan0, pixels.Length);
        } finally {
            bmp.UnlockBits(data);
        }
        return bmp;
    }

    public static string ExtractBase64(string path, int size) {
        IntPtr hBitmap = IntPtr.Zero;
        try {
            Guid iid = new Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b");
            IShellItemImageFactory factory;
            SHCreateItemFromParsingName(path, IntPtr.Zero, iid, out factory);
            SIZE sz = new SIZE { cx = size, cy = size };
            // SIIGBF_BIGGERSIZEOK (0x01) | SIIGBF_ICONONLY (0x04)
            int hr = factory.GetImage(sz, 0x05, out hBitmap);
            if (hr != 0 || hBitmap == IntPtr.Zero) return null;
            using (Bitmap bmp = HBitmapToArgbBitmap(hBitmap)) {
                if (bmp == null) return null;
                using (MemoryStream ms = new MemoryStream()) {
                    bmp.Save(ms, ImageFormat.Png);
                    return Convert.ToBase64String(ms.ToArray());
                }
            }
        } catch {
            return null;
        } finally {
            if (hBitmap != IntPtr.Zero) DeleteObject(hBitmap);
        }
    }
}
'@

Add-Type -TypeDefinition $code -ReferencedAssemblies System.Drawing
[Console]::Out.WriteLine("READY")
[Console]::Out.Flush()

while ($true) {
    $line = [Console]::In.ReadLine()
    if ($null -eq $line) { break }
    $line = $line.Trim()
    if ($line.Length -eq 0) { continue }
    try {
        $req = $line | ConvertFrom-Json
        if ($req.op -eq "prepareClick") {
            $st = [ShellIconExtractor]::PrepareDockClick()
            $resp = @{ id = $req.id; fgstate = $st } | ConvertTo-Json -Compress
        } elseif ($req.op -eq "fgstate") {
            $st = [ShellIconExtractor]::GetForegroundState()
            $resp = @{ id = $req.id; fgstate = $st } | ConvertTo-Json -Compress
        } elseif ($req.op -eq "embed") {
            $ok = [ShellIconExtractor]::EmbedAsTaskbarChild([long]$req.hwnd, [bool]$req.embed)
            $resp = @{ id = $req.id; ok = $ok } | ConvertTo-Json -Compress
        } elseif ($req.op -eq "watch") {
            $ok = [ShellIconExtractor]::StartDockZOrderHook([long]$req.hwnd)
            $resp = @{ id = $req.id; ok = $ok } | ConvertTo-Json -Compress
        } elseif ($req.op -eq "checkraise") {
            $fs = [ShellIconExtractor]::GetForegroundState()
            $raised = $false
            if ($fs -ne "fullscreen") {
                $raised = [ShellIconExtractor]::RaiseIfBelowTaskbar([long]$req.hwnd)
            }
            $resp = @{ id = $req.id; fgstate = $fs; raised = $raised } | ConvertTo-Json -Compress
        } elseif ($req.op -eq "raise") {
            $ok = [ShellIconExtractor]::RaiseNoActivate([long]$req.hwnd)
            $resp = @{ id = $req.id; ok = $ok } | ConvertTo-Json -Compress
        } elseif ($req.op -eq "harden") {
            $ok = [ShellIconExtractor]::HardenOverlayWindow([long]$req.hwnd, [bool]$req.noActivate)
            $resp = @{ id = $req.id; ok = $ok } | ConvertTo-Json -Compress
        } elseif ($req.op -eq "owner") {
            $ok = [ShellIconExtractor]::SetTaskbarOwner([long]$req.hwnd, [bool]$req.attach)
            $resp = @{ id = $req.id; ok = $ok } | ConvertTo-Json -Compress
        } else {
            $b64 = [ShellIconExtractor]::ExtractBase64([string]$req.path, 64)
            $resp = @{ id = $req.id; icon = $b64 } | ConvertTo-Json -Compress
        }
        [ShellIconExtractor]::WriteStdoutLine($resp)
    } catch {
        $resp = @{ id = 0; icon = $null } | ConvertTo-Json -Compress
        [ShellIconExtractor]::WriteStdoutLine($resp)
    }
}
