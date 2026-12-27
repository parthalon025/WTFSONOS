# What a person and a screen reader find in the window of a preview, and pressing its buttons. Speaks
# to that one window only, never to the keyboard or mouse of the PC. preview.mjs runs it.
param(
    # The process that shows the window.
    [Parameter(Mandatory)][int]$Id,
    # The accessible name of a button to press first.
    [string]$Press,
    # Tab, Enter, Escape or Space, sent to the control that has the focus.
    [string]$Key,
    # Wait until the window shows this text.
    [string]$Title,
    # Save a picture of the window here.
    [string]$Save
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName Accessibility, System.Drawing
Add-Type -ReferencedAssemblies Accessibility, System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Text;

public static class Win {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct Gui {
        public int Size, Flags; public IntPtr Active, Focus, Capture, Menu, Move, Caret; public Rect CaretRect;
    }
    delegate bool Each(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref Gui info);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out Rect rect, int size);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr window, IntPtr target, int flags);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, int message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);

    public static void SeePixels() { SetProcessDpiAwarenessContext((IntPtr)(-4)); }

    static string Read(Func<StringBuilder, int> read) {
        StringBuilder text = new StringBuilder(1024);
        read(text);
        return text.ToString();
    }

    // The dialog of the process that shows `text`, or its first one.
    public static IntPtr Find(int wanted, string text) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, data) => {
            int process;
            GetWindowThreadProcessId(window, out process);
            if (process != wanted || !IsWindowVisible(window) || Read(t => GetClassName(window, t, 1024)) != "#32770") return true;
            if (!string.IsNullOrEmpty(text) && !Texts(window).Contains(text)) return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    [DllImport("oleacc.dll")] static extern int AccessibleObjectFromWindow(IntPtr window, uint part, ref Guid id, [MarshalAs(UnmanagedType.Interface)] out Accessibility.IAccessible found);

    // What Windows tells a screen reader about a control. UI Automation takes it from the same place.
    static Accessibility.IAccessible Spoken(IntPtr control) {
        Guid id = new Guid("618736e0-3c3d-11cf-810c-00aa00389b71");
        Accessibility.IAccessible found;
        AccessibleObjectFromWindow(control, 0xFFFFFFFC, ref id, out found);
        return found;
    }

    public static string Name(IntPtr control) { return Spoken(control).get_accName(0); }

    // Visible controls that can be pressed: ROLE_SYSTEM_PUSHBUTTON.
    public static List<IntPtr> Buttons(IntPtr window) {
        List<IntPtr> buttons = new List<IntPtr>();
        EnumChildWindows(window, (child, data) => {
            if (IsWindowVisible(child) && (int)Spoken(child).get_accRole(0) == 0x2B) buttons.Add(child);
            return true;
        }, IntPtr.Zero);
        return buttons;
    }

    // STATE_SYSTEM_FOCUSABLE and WS_TABSTOP: Tab reaches it.
    public static bool Reachable(IntPtr control) {
        return ((int)Spoken(control).get_accState(0) & 0x100000) != 0 && (GetWindowLong(control, -16) & 0x10000) != 0;
    }

    [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr window, int index);

    // As assistive programs press a button: BM_CLICK. Does not wait for the answer.
    public static void Press(IntPtr button) { PostMessage(button, 0xF5, IntPtr.Zero, IntPtr.Zero); }

    public static List<string> Texts(IntPtr window) {
        List<string> texts = new List<string>();
        EnumChildWindows(window, (child, data) => {
            string text = Read(t => GetWindowText(child, t, 1024));
            if (IsWindowVisible(child) && text != "") texts.Add(text);
            return true;
        }, IntPtr.Zero);
        return texts;
    }

    // Works for a window behind others too: the focus inside its own thread.
    public static IntPtr Focus(IntPtr window) {
        int process;
        Gui info = new Gui();
        info.Size = Marshal.SizeOf(info);
        GetGUIThreadInfo(GetWindowThreadProcessId(window, out process), ref info);
        return info.Focus;
    }

    public static void Key(IntPtr control, int key) {
        PostMessage(control, 0x100, (IntPtr)key, (IntPtr)1);
        PostMessage(control, 0x101, (IntPtr)key, (IntPtr)0xC0000001L);
    }

    public static void Save(IntPtr window, string file) {
        Rect all, seen;
        GetWindowRect(window, out all);
        // Without the invisible border that Windows adds for resizing: DWMWA_EXTENDED_FRAME_BOUNDS.
        DwmGetWindowAttribute(window, 9, out seen, 16);
        using (Bitmap picture = new Bitmap(all.R - all.L, all.B - all.T))
        using (Graphics graphics = Graphics.FromImage(picture)) {
            IntPtr target = graphics.GetHdc();
            PrintWindow(window, target, 2);
            graphics.ReleaseHdc(target);
            Rectangle part = new Rectangle(seen.L - all.L, seen.T - all.T, seen.R - seen.L, seen.B - seen.T);
            using (Bitmap cropped = picture.Clone(part, picture.PixelFormat)) cropped.Save(file);
        }
    }
}
'@
[Win]::SeePixels()

$window = [IntPtr]::Zero
$until = (Get-Date).AddSeconds(8)
while ((Get-Date) -lt $until) {
    $window = [Win]::Find($Id, $Title)
    if ($window -ne [IntPtr]::Zero) { break }
    Start-Sleep -Milliseconds 50
}
if ($window -eq [IntPtr]::Zero) { throw "The window with '$Title' did not come." }
# The page draws itself, and its frame follows the focus.
Start-Sleep -Milliseconds 250

$buttons = @{}
foreach ($button in [Win]::Buttons($window)) { $buttons[[Win]::Name($button)] = $button }
$focus = [Win]::Focus($window)
$shown = @{
    window  = [Win]::Name($window)
    texts   = @([Win]::Texts($window))
    buttons = @($buttons.Keys | Sort-Object)
    skipped = @($buttons.Keys | Where-Object { -not [Win]::Reachable($buttons[$_]) })
    focus   = if ($focus -ne [IntPtr]::Zero) { [Win]::Name($focus) }
}
if ($Save) { [Win]::Save($window, $Save) }
if ($Press) {
    if (-not $buttons.ContainsKey($Press)) { throw "There is no button '$Press'. There are: $($shown.buttons -join ' | ')" }
    [Win]::Press($buttons[$Press])
}
if ($Key) { [Win]::Key($focus, @{ Tab = 9; Enter = 13; Escape = 27; Space = 32 }[$Key]) }
$shown | ConvertTo-Json -Depth 4 -Compress
