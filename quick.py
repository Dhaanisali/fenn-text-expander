"""The two global hotkeys, the quick search box and the fill-in box, with nothing but ctypes.

Ctrl+Alt+Shift+P pauses or resumes expansion; Ctrl+Alt+Shift+F opens a small search box over
the app you are in. Up/Down choose, Enter (or a click) types the snippet there,
Esc closes. Each can be switched off. Both are registered with RegisterHotKey, so no keyboard hook is
needed and they work while expansion is off. The box is our own window because
it has to take the keyboard and then hand it back to the app underneath.
"""

import ctypes
import threading
import time
from ctypes import wintypes

IS_WINDOWS = hasattr(ctypes, "WinDLL")
HOTKEYS = {1: ("pause", "P", "Ctrl+Alt+Shift+P"), 2: ("search", "F", "Ctrl+Alt+Shift+F")}
ROWS = 7
WIDTH, FIELD, ROW, FOOT = 520, 52, 46, 28               # points at 100% scaling
GRACE = 0.8                                             # seconds after opening in which losing focus doesn't close a box

VK_BACK, VK_TAB, VK_RETURN, VK_ESCAPE, VK_UP, VK_DOWN = 0x08, 0x09, 0x0D, 0x1B, 0x26, 0x28


class Picker:
    """What is typed and which row is chosen, kept apart from Windows so it can be tested.
    `find(query)` returns [(id, shortcut, preview, "#RRGGBB")]."""

    def __init__(self, find):
        self.find, self.query, self.sel = find, "", 0
        self.items = find("")[:ROWS]

    def char(self, ch):
        if ch.isprintable() and len(self.query) < 60:
            self._set(self.query + ch)

    def key(self, vk):
        """"pick", "close" or None."""
        if vk == VK_ESCAPE:
            return "close"
        if vk == VK_RETURN:
            return "pick" if self.items else None
        if vk == VK_BACK:
            self._set(self.query[:-1])
        elif vk in (VK_UP, VK_DOWN) and self.items:
            self.sel = (self.sel + (1 if vk == VK_DOWN else -1)) % len(self.items)
        return None

    def _set(self, query):
        self.query, self.sel = query, 0
        self.items = self.find(query)[:ROWS]

    def chosen(self):
        return self.items[self.sel][0] if self.items else None


class Form:
    """The fill-in box: one value per name. Enter goes down the fields and finishes on the last."""

    def __init__(self, title, names, paste=lambda: ""):
        self.title, self.names, self.paste = title, list(names), paste
        self.values, self.sel = [""] * len(names), 0

    def char(self, ch):
        if ch == "\x16":                                     # Ctrl+V: the first copied line
            ch = "".join(c for c in (self.paste().splitlines() or [""])[0] if c.isprintable())
        if ch.isprintable():
            self.values[self.sel] = (self.values[self.sel] + ch)[:500]

    def key(self, vk):
        """"pick", "close" or None."""
        if vk == VK_ESCAPE:
            return "close"
        if vk == VK_RETURN and self.sel == len(self.names) - 1:
            return "pick"
        if vk == VK_BACK:
            self.values[self.sel] = self.values[self.sel][:-1]
        elif vk in (VK_RETURN, VK_TAB, VK_DOWN, VK_UP):
            self.sel = (self.sel + (-1 if vk == VK_UP else 1)) % len(self.names)
        return None

    def answers(self):
        return dict(zip(self.names, self.values))


def colorref(hex_colour):
    r, g, b = (int(hex_colour[i:i + 2], 16) for i in (1, 3, 5))
    return r | g << 8 | b << 16


if IS_WINDOWS:
    u = ctypes.WinDLL("user32", use_last_error=True)
    g = ctypes.WinDLL("gdi32")
    k = ctypes.WinDLL("kernel32")
    LRESULT = ctypes.c_ssize_t
    WNDPROC = ctypes.WINFUNCTYPE(LRESULT, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)

    class WNDCLASSW(ctypes.Structure):
        _fields_ = [("style", wintypes.UINT), ("lpfnWndProc", WNDPROC), ("cbClsExtra", ctypes.c_int),
                    ("cbWndExtra", ctypes.c_int), ("hInstance", wintypes.HINSTANCE), ("hIcon", wintypes.HICON),
                    ("hCursor", wintypes.HANDLE), ("hbrBackground", wintypes.HBRUSH),
                    ("lpszMenuName", wintypes.LPCWSTR), ("lpszClassName", wintypes.LPCWSTR)]

    class PAINTSTRUCT(ctypes.Structure):
        _fields_ = [("hdc", wintypes.HDC), ("fErase", wintypes.BOOL), ("rcPaint", wintypes.RECT),
                    ("fRestore", wintypes.BOOL), ("fIncUpdate", wintypes.BOOL), ("rgbReserved", ctypes.c_byte * 32)]

    class MONITORINFO(ctypes.Structure):
        _fields_ = [("cbSize", wintypes.DWORD), ("rcMonitor", wintypes.RECT), ("rcWork", wintypes.RECT),
                    ("dwFlags", wintypes.DWORD)]

    def _sig(fn, res, *args):
        fn.restype, fn.argtypes = res, list(args)

    H, I, P = wintypes.HANDLE, ctypes.c_int, ctypes.POINTER
    _sig(u.DefWindowProcW, LRESULT, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)
    _sig(u.CreateWindowExW, wintypes.HWND, wintypes.DWORD, wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.DWORD,
         I, I, I, I, wintypes.HWND, wintypes.HMENU, wintypes.HINSTANCE, wintypes.LPVOID)
    _sig(u.RegisterClassW, wintypes.ATOM, P(WNDCLASSW))
    _sig(u.RegisterHotKey, wintypes.BOOL, wintypes.HWND, I, wintypes.UINT, wintypes.UINT)
    _sig(u.GetForegroundWindow, wintypes.HWND)
    _sig(u.SetForegroundWindow, wintypes.BOOL, wintypes.HWND)
    _sig(u.DestroyWindow, wintypes.BOOL, wintypes.HWND)
    _sig(u.SetTimer, ctypes.c_size_t, wintypes.HWND, ctypes.c_size_t, wintypes.UINT, ctypes.c_void_p)
    _sig(u.ShowWindow, wintypes.BOOL, wintypes.HWND, I)
    _sig(u.InvalidateRect, wintypes.BOOL, wintypes.HWND, P(wintypes.RECT), wintypes.BOOL)
    _sig(u.BeginPaint, wintypes.HDC, wintypes.HWND, P(PAINTSTRUCT))
    _sig(u.EndPaint, wintypes.BOOL, wintypes.HWND, P(PAINTSTRUCT))
    _sig(u.FillRect, I, wintypes.HDC, P(wintypes.RECT), wintypes.HBRUSH)
    _sig(u.DrawTextW, I, wintypes.HDC, wintypes.LPCWSTR, I, P(wintypes.RECT), wintypes.UINT)
    _sig(u.MonitorFromWindow, H, wintypes.HWND, wintypes.DWORD)
    _sig(u.GetMonitorInfoW, wintypes.BOOL, H, P(MONITORINFO))
    _sig(u.PostThreadMessageW, wintypes.BOOL, wintypes.DWORD, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM)
    _sig(g.CreateSolidBrush, wintypes.HBRUSH, wintypes.DWORD)
    _sig(g.CreateFontW, H, I, I, I, I, I, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD,
         wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, wintypes.LPCWSTR)
    _sig(g.SelectObject, H, wintypes.HDC, H)
    _sig(g.DeleteObject, wintypes.BOOL, H)
    _sig(g.SetTextColor, wintypes.DWORD, wintypes.HDC, wintypes.DWORD)
    _sig(g.SetBkMode, I, wintypes.HDC, I)
    _sig(g.CreateCompatibleDC, wintypes.HDC, wintypes.HDC)
    _sig(g.CreateCompatibleBitmap, H, wintypes.HDC, I, I)
    _sig(g.BitBlt, wintypes.BOOL, wintypes.HDC, I, I, I, I, wintypes.HDC, I, I, wintypes.DWORD)
    _sig(g.DeleteDC, wintypes.BOOL, wintypes.HDC)
    _sig(k.GetModuleHandleW, wintypes.HMODULE, wintypes.LPCWSTR)
    _sig(u.GetWindowThreadProcessId, wintypes.DWORD, wintypes.HWND, P(wintypes.DWORD))
    _sig(u.AttachThreadInput, wintypes.BOOL, wintypes.DWORD, wintypes.DWORD, wintypes.BOOL)


class Desk:
    """One thread that owns the hotkeys, the search box and the fill-in box.
    on_pause() and on_pick(snippet_id, hwnd) are called on that thread."""

    def __init__(self, find, on_pause, on_pick, log=lambda m: None, paste=lambda: ""):
        self.paste, self._request, self._done = paste, None, None
        self.find, self.on_pause, self.on_pick, self.log = find, on_pause, on_pick, log
        self.failed = []                    # hotkeys another program already has
        self._wanted, self._applied = set(), threading.Event()
        self._tid = self._hwnd = self._target = self._picker = None
        self._opened = 0.0
        self._scale = 1.0

    def start(self):
        if not IS_WINDOWS:
            return
        ready = threading.Event()
        threading.Thread(target=self._loop, args=(ready,), daemon=True, name="desk").start()
        ready.wait(2)

    def set_keys(self, wanted):
        """Registers the wanted hotkeys ("search", "pause") and releases the others.
        Returns the ones another program already has."""
        self._wanted = set(wanted)
        if self._tid:
            self._applied.clear()
            u.PostThreadMessageW(self._tid, 0x8000, 0, 0)               # WM_APP: only our thread may register
            self._applied.wait(1)
        return self.failed

    def _register(self):
        failed = []
        for hid, (name, letter, label) in HOTKEYS.items():
            u.UnregisterHotKey(None, hid)
            if name in self._wanted and not u.RegisterHotKey(None, hid, 0x0002 | 0x0001 | 0x0004 | 0x4000, ord(letter)):   # Ctrl, Alt, Shift, no repeat
                failed.append(label)
        self.failed = failed
        self._applied.set()

    def ask(self, title, names, hwnd, done):
        """Any thread: shows the fill-in box over `hwnd`; done(values) or done(None) follows."""
        if not self._tid:
            return done(None)
        self._request = (title, names, hwnd, done)
        u.PostThreadMessageW(self._tid, 0x8001, 0, 0)

    def stop(self):
        if self._tid:
            u.PostThreadMessageW(self._tid, 0x0012, 0, 0)               # WM_QUIT

    def _loop(self, ready):
        try:
            u.SetThreadDpiAwarenessContext.argtypes = [ctypes.c_void_p]
            u.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))         # sharp text on scaled screens
        except AttributeError:
            pass
        self._tid = k.GetCurrentThreadId()
        self._proc = WNDPROC(self._wndproc)
        cls = WNDCLASSW(lpfnWndProc=self._proc, hInstance=k.GetModuleHandleW(None),
                        lpszClassName="FennTextExpanderSearch")
        u.RegisterClassW(ctypes.byref(cls))
        msg = wintypes.MSG()
        u.PeekMessageW(ctypes.byref(msg), None, 0, 0, 0)                # makes the queue set_keys posts to
        ready.set()
        while u.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            try:
                if msg.message == 0x8000 and not msg.hWnd:              # set_keys
                    self._register()
                elif msg.message == 0x8001 and not msg.hWnd:            # ask
                    self._open_form()
                elif msg.message == 0x0312:                             # WM_HOTKEY
                    self.on_pause() if HOTKEYS[msg.wParam][0] == "pause" else self._open()
                else:
                    u.TranslateMessage(ctypes.byref(msg))
                    u.DispatchMessageW(ctypes.byref(msg))
            except Exception as e:                                      # the hotkeys must survive
                self.log(f"Text Expander search: {type(e).__name__}: {e}")

    # The two boxes -------------------------------------------------------------------

    def _px(self, v):
        return int(v * self._scale)

    def _open(self):
        if self._hwnd:
            return self._close()
        self._show(Picker(self.find), u.GetForegroundWindow())

    def _open_form(self):
        self._close()
        title, names, target, done = self._request
        if u.GetForegroundWindow() != target:               # you moved on: don't pop up somewhere else
            return done(None)
        self._done = done
        self._show(Form(title, names, self.paste), target)

    def _height(self):
        m = self._model
        return FIELD + ROW * (len(m.names) if isinstance(m, Form) else ROWS) + FOOT

    def _show(self, model, target):
        self._model, self._target = model, target
        self._opened = time.monotonic()                   # before the window exists: its first focus change counts too
        info = MONITORINFO(cbSize=ctypes.sizeof(MONITORINFO))
        u.GetMonitorInfoW(u.MonitorFromWindow(self._target, 2), ctypes.byref(info))
        work = info.rcWork
        try:
            dpi = u.GetDpiForWindow(self._target)
        except AttributeError:
            dpi = 96
        self._scale = max(1.0, (dpi or 96) / 96)
        w, h = self._px(WIDTH), self._px(self._height())
        x, y = (work.left + work.right - w) // 2, work.top + (work.bottom - work.top - h) // 3
        self._hwnd = u.CreateWindowExW(0x0008 | 0x0080, "FennTextExpanderSearch", "Text Expander search",   # topmost, no taskbar button
                                       0x80000000, x, y, w, h, None, None, k.GetModuleHandleW(None), None)
        try:                                                            # rounded corners on Windows 11
            ctypes.WinDLL("dwmapi").DwmSetWindowAttribute(wintypes.HWND(self._hwnd), 33,
                                                          ctypes.byref(ctypes.c_int(2)), 4)
        except (OSError, AttributeError):
            pass
        u.ShowWindow(self._hwnd, 5)
        self._focus(self._hwnd)
        u.SetTimer(self._hwnd, 1, 100, None)    # Windows doesn't always say we lost focus, so also look

    def _focus(self, hwnd):
        u.SetForegroundWindow(hwnd)
        front = u.GetForegroundWindow()
        if front != hwnd:                       # Windows refuses unless we share the front app's input for a moment
            other = u.GetWindowThreadProcessId(front, None)
            u.AttachThreadInput(other, self._tid, True)
            u.SetForegroundWindow(hwnd)
            u.AttachThreadInput(other, self._tid, False)

    def _close(self, ok=False):
        hwnd, target, self._hwnd = self._hwnd, self._target, None
        if not hwnd:
            return
        if u.GetForegroundWindow() == hwnd:
            u.SetForegroundWindow(target)                               # while we still may
        u.DestroyWindow(hwnd)
        self._finish(ok, target)

    def _finish(self, ok, target):
        m = self._model
        if isinstance(m, Form):
            done, self._done = self._done, None
            if done:
                done(m.answers() if ok else None)
        elif ok and m.chosen():
            self.on_pick(m.chosen(), target)

    def _wndproc(self, hwnd, msg, wp, lp):
        p = self._model
        if msg == 0x000F:                                               # WM_PAINT
            self._paint(hwnd)
            return 0
        if msg == 0x0014:                                               # WM_ERASEBKGND: painted in one go
            return 1
        if hwnd == self._hwnd:
            if msg == 0x0100:                                           # WM_KEYDOWN
                act = p.key(wp)
                if act:
                    self._close(act == "pick")
                else:
                    u.InvalidateRect(hwnd, None, False)
                return 0
            if msg == 0x0102:                                           # WM_CHAR
                p.char(chr(wp))
                u.InvalidateRect(hwnd, None, False)
                return 0
            if msg in (0x0200, 0x0202):                                 # mouse move, left button up
                i = (((lp >> 16) & 0xFFFF) - self._px(FIELD)) // self._px(ROW)
                if isinstance(p, Form):
                    if msg == 0x0202 and 0 <= i < len(p.names):
                        p.sel = i
                        u.InvalidateRect(hwnd, None, False)
                elif 0 <= i < len(p.items):
                    if p.sel != i:
                        p.sel = i
                        u.InvalidateRect(hwnd, None, False)
                    if msg == 0x0202:
                        self._close(True)
                return 0
            if (msg == 0x0006 and (wp & 0xFFFF) == 0) or (msg == 0x0113 and u.GetForegroundWindow() != hwnd):   # left
                if time.monotonic() - self._opened < GRACE:     # something grabbed focus as we opened: take it back
                    if msg == 0x0113:
                        self._focus(hwnd)
                    return 0
                self._hwnd = None
                u.DestroyWindow(hwnd)
                self._finish(False, self._target)
                return 0
        return u.DefWindowProcW(hwnd, msg, wp, lp)

    def _paint(self, hwnd):
        ps = PAINTSTRUCT()
        hdc = u.BeginPaint(hwnd, ctypes.byref(ps))
        px, p = self._px, self._model
        w, h = px(WIDTH), px(self._height())
        mem = g.CreateCompatibleDC(hdc)
        bmp = g.CreateCompatibleBitmap(hdc, w, h)
        old = g.SelectObject(mem, bmp)
        g.SetBkMode(mem, 1)
        fonts = [g.CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face)
                 for size, weight, face in ((18, 400, "Segoe UI"), (15, 700, "Consolas"), (13, 400, "Segoe UI"))]

        def box(left, top, right, bottom, colour):
            brush = g.CreateSolidBrush(colorref(colour))
            u.FillRect(mem, ctypes.byref(wintypes.RECT(left, top, right, bottom)), brush)
            g.DeleteObject(brush)

        def text(value, font, colour, left, top, right, bottom, centre=False):
            g.SelectObject(mem, fonts[font])
            g.SetTextColor(mem, colorref(colour))
            flags = 0x20 | 0x04 | 0x8000 | 0x800 | (0x01 if centre else 0)   # one line, middle, ellipsis, no &
            u.DrawTextW(mem, value, -1, ctypes.byref(wintypes.RECT(left, top, right, bottom)), flags)

        box(0, 0, w, h, "#1C1D22")
        if isinstance(p, Form):
            text(p.title, 0, "#F2F2F2", px(18), 0, w - px(18), px(FIELD))
            box(0, px(FIELD) - 1, w, px(FIELD), "#35363D")
            for i, (name, value) in enumerate(zip(p.names, p.values)):
                top = px(FIELD + ROW * i)
                box(px(150), top + px(6), w - px(14), top + px(ROW - 6), "#34324A" if i == p.sel else "#26272D")
                text(name, 2, "#B4A7FF", px(18), top, px(142), top + px(ROW))
                shown = value + "\u258f" if i == p.sel else value
                while len(shown) > 52:                  # keep the end in view while typing a long value
                    shown = "\u2026" + shown[-51:]
                text(shown, 2, "#F2F2F2", px(162), top, w - px(24), top + px(ROW))
            text("Enter next, then types it     Esc cancels", 2, "#8B8C94", 0, h - px(FOOT), w, h - px(4), centre=True)
        else:
            text(p.query + "▏" if p.query else "Search snippets…", 0, "#F2F2F2" if p.query else "#9A9BA3",
                 px(18), 0, w - px(18), px(FIELD))
            box(0, px(FIELD) - 1, w, px(FIELD), "#35363D")
            for i, (_, shortcut, preview, colour) in enumerate(p.items):
                top = px(FIELD + ROW * i)
                if i == p.sel:
                    box(px(6), top + px(3), w - px(6), top + px(ROW - 3), "#34324A")
                box(px(14), top + px(12), px(18), top + px(ROW - 12), colour)
                text(shortcut, 1, "#B4A7FF", px(28), top, px(170), top + px(ROW))
                text(preview, 2, "#E4E4E7", px(178), top, w - px(18), top + px(ROW))
            if not p.items:
                text("No snippets match", 2, "#9A9BA3", 0, px(FIELD), w, px(FIELD + ROW), centre=True)
            text("↑↓ choose     Enter types it     Esc closes", 2, "#8B8C94", 0, h - px(FOOT), w, h - px(4), centre=True)
        g.BitBlt(hdc, 0, 0, w, h, mem, 0, 0, 0x00CC0020)
        g.SelectObject(mem, old)
        for obj in fonts + [bmp]:
            g.DeleteObject(obj)
        g.DeleteDC(mem)
        u.EndPaint(hwnd, ctypes.byref(ps))
