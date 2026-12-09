"""System-wide text expansion on Windows, with nothing but ctypes.

How it works
  - A low-level keyboard hook (WH_KEYBOARD_LL) sees each key press in any app.
    It keeps only the last few characters typed (as many as the longest
    shortcut), in memory, and forgets them whenever focus moves, a navigation
    key or a Ctrl/Alt/Win shortcut is pressed. Nothing typed is logged or saved.
  - When a trigger key (Space, Tab or Enter) follows a known shortcut, the hook
    swallows that key and hands the expansion to a worker thread. The worker
    checks the focused field is not a password box, deletes the shortcut with
    Backspace, and types the text with SendInput (KEYEVENTF_UNICODE, so any
    character works). New lines are typed as Shift+Enter, so chat apps add a
    line instead of sending the message.
  - {cursor} in a snippet leaves the caret there (Left arrow presses), a
    capital in the typed shortcut capitalises the text (/Hi, /HI), and a
    Backspace straight after an expansion puts the typed shortcut back.
  - Our own keystrokes carry a marker in dwExtraInfo and are ignored by the hook.

The hook runs only while expansion is turned on; turning it off removes it.
Windows does not let a normal program type into a program running as
administrator, so those windows are skipped instead of half-expanding.
"""

import ctypes
import os
import re
import queue
import threading
import time
from ctypes import wintypes

IS_WINDOWS = os.name == "nt"

WH_KEYBOARD_LL, WH_MOUSE_LL = 13, 14
MOUSE_DOWN = {0x0201, 0x0204, 0x0207, 0x020B}         # left, right, middle, X button pressed
WM_KEYDOWN, WM_SYSKEYDOWN, WM_QUIT = 0x0100, 0x0104, 0x0012
VK_BACK, VK_TAB, VK_RETURN, VK_SHIFT, VK_CONTROL, VK_MENU = 0x08, 0x09, 0x0D, 0x10, 0x11, 0x12
VK_ESCAPE, VK_SPACE, VK_LWIN, VK_RWIN = 0x1B, 0x20, 0x5B, 0x5C
VK_LEFT, VK_DELETE = 0x25, 0x2E
VK_PACKET = 0xE7                        # a character sent as Unicode (on-screen keyboards, some IMEs, remote tools)
PACKET_KEYS = {" ": VK_SPACE, "\t": VK_TAB, "\r": VK_RETURN, "\n": VK_RETURN}
MODIFIERS = {VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, 0x14, 0x90, 0x91,   # caps, num, scroll lock
             0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5}
NAVIGATION = set(range(0x21, 0x2F)) | {VK_ESCAPE} | set(range(0x70, 0x88))      # page/arrows/ins/del, F1-F24
TRIGGER_KEYS = {VK_SPACE: "space", VK_TAB: "tab", VK_RETURN: "enter"}
TRIGGER_TEXT = {"space": " ", "tab": "", "enter": "", "insert": ""}    # Space stays after the text; Tab/Enter are used up
KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE = 0x0001, 0x0002, 0x0004
CURSOR, CLIPBOARD = "{cursor}", "{clipboard}"
MAX_CLIPBOARD = 20000
MARK = 0x46454E58                       # "FENX": tags our own SendInput events
ES_PASSWORD = 0x0020
BOUNDARY = set(" \t\r\n([{<\"'`,;")
MAX_SHORTCUT = 32

# Programs we never type into: password managers, Windows sign-in and UAC
# prompts, and Fenn itself (so editing a snippet never expands it).
ALWAYS_SKIP = {"fenn.exe", "credentialuibroker.exe", "logonui.exe", "consent.exe", "lockapp.exe"}
DEFAULT_EXCLUDED = ["keepass.exe", "keepassxc.exe", "1password.exe", "bitwarden.exe",
                    "lastpass.exe", "dashlane.exe", "enpass.exe", "proton pass.exe"]

ULONG_PTR = ctypes.c_size_t
LRESULT = ctypes.c_ssize_t


class KBDLLHOOKSTRUCT(ctypes.Structure):
    _fields_ = [("vkCode", wintypes.DWORD), ("scanCode", wintypes.DWORD), ("flags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ULONG_PTR)]


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD), ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ULONG_PTR)]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG), ("mouseData", wintypes.DWORD),
                ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD), ("dwExtraInfo", ULONG_PTR)]


class HARDWAREINPUT(ctypes.Structure):
    _fields_ = [("uMsg", wintypes.DWORD), ("wParamL", wintypes.WORD), ("wParamH", wintypes.WORD)]


class _INPUTUNION(ctypes.Union):
    _fields_ = [("mi", MOUSEINPUT), ("ki", KEYBDINPUT), ("hi", HARDWAREINPUT)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", wintypes.DWORD), ("u", _INPUTUNION)]


class GUITHREADINFO(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.DWORD), ("flags", wintypes.DWORD), ("hwndActive", wintypes.HWND),
                ("hwndFocus", wintypes.HWND), ("hwndCapture", wintypes.HWND), ("hwndMenuOwner", wintypes.HWND),
                ("hwndMoveSize", wintypes.HWND), ("hwndCaret", wintypes.HWND), ("rcCaret", wintypes.RECT)]


HOOKPROC = ctypes.WINFUNCTYPE(LRESULT, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM) if IS_WINDOWS else None

if IS_WINDOWS:
    user32 = ctypes.WinDLL("user32", use_last_error=True)
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    advapi32 = ctypes.WinDLL("advapi32", use_last_error=True)
    user32.SetWindowsHookExW.restype = wintypes.HHOOK
    user32.SetWindowsHookExW.argtypes = [ctypes.c_int, HOOKPROC, wintypes.HINSTANCE, wintypes.DWORD]
    user32.CallNextHookEx.restype = LRESULT
    user32.CallNextHookEx.argtypes = [wintypes.HHOOK, ctypes.c_int, wintypes.WPARAM, wintypes.LPARAM]
    user32.UnhookWindowsHookEx.argtypes = [wintypes.HHOOK]
    user32.GetMessageW.argtypes = [ctypes.POINTER(wintypes.MSG), wintypes.HWND, wintypes.UINT, wintypes.UINT]
    user32.PostThreadMessageW.argtypes = [wintypes.DWORD, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    user32.GetForegroundWindow.restype = wintypes.HWND
    user32.GetWindowThreadProcessId.restype = wintypes.DWORD
    user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    user32.GetGUIThreadInfo.argtypes = [wintypes.DWORD, ctypes.POINTER(GUITHREADINFO)]
    user32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
    user32.GetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int]
    user32.GetKeyboardLayout.restype = wintypes.HKL
    user32.GetKeyboardLayout.argtypes = [wintypes.DWORD]
    user32.ToUnicodeEx.argtypes = [wintypes.UINT, wintypes.UINT, ctypes.POINTER(ctypes.c_ubyte),
                                   wintypes.LPWSTR, ctypes.c_int, wintypes.UINT, wintypes.HKL]
    user32.GetAsyncKeyState.restype = ctypes.c_short
    user32.SendInput.argtypes = [wintypes.UINT, ctypes.POINTER(INPUT), ctypes.c_int]
    kernel32.GetModuleHandleW.restype = wintypes.HMODULE
    kernel32.GetModuleHandleW.argtypes = [wintypes.LPCWSTR]
    kernel32.OpenProcess.restype = wintypes.HANDLE
    kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel32.QueryFullProcessImageNameW.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.LPWSTR,
                                                    ctypes.POINTER(wintypes.DWORD)]
    kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel32.GetCurrentProcess.restype = wintypes.HANDLE
    kernel32.GetCurrentThreadId.restype = wintypes.DWORD
    advapi32.OpenProcessToken.argtypes = [wintypes.HANDLE, wintypes.DWORD, ctypes.POINTER(wintypes.HANDLE)]
    advapi32.GetTokenInformation.argtypes = [wintypes.HANDLE, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD,
                                             ctypes.POINTER(wintypes.DWORD)]


def _down(vk):
    return bool(user32.GetAsyncKeyState(vk) & 0x8000)


def _elevated(handle):
    """True/False for a process handle's token elevation, None if it can't be read."""
    tok = wintypes.HANDLE()
    if not advapi32.OpenProcessToken(handle, 0x0008, ctypes.byref(tok)):        # TOKEN_QUERY
        return None
    try:
        val, size = wintypes.DWORD(), wintypes.DWORD()
        if not advapi32.GetTokenInformation(tok, 20, ctypes.byref(val), 4, ctypes.byref(size)):   # TokenElevation
            return None
        return bool(val.value)
    finally:
        kernel32.CloseHandle(tok)


def window_info(hwnd):
    """(exe name in lower case or None, elevated True/False/None) for a window."""
    pid = wintypes.DWORD()
    user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
    h = kernel32.OpenProcess(0x1000, False, pid.value)                         # QUERY_LIMITED_INFORMATION
    if not h:
        return None, None
    try:
        buf, size = ctypes.create_unicode_buffer(520), wintypes.DWORD(520)
        name = None
        if kernel32.QueryFullProcessImageNameW(h, 0, buf, ctypes.byref(size)):
            name = os.path.basename(buf.value).lower()
        return name, _elevated(h)
    finally:
        kernel32.CloseHandle(h)


def _focused_control(hwnd):
    tid = user32.GetWindowThreadProcessId(hwnd, None)
    info = GUITHREADINFO(cbSize=ctypes.sizeof(GUITHREADINFO))
    if user32.GetGUIThreadInfo(tid, ctypes.byref(info)) and info.hwndFocus:
        return info.hwndFocus
    return hwnd


def classic_password_box(hwnd):
    """A Win32 edit box with the password style (fast, used inside the hook)."""
    focus = _focused_control(hwnd)
    cls = ctypes.create_unicode_buffer(64)
    user32.GetClassNameW(focus, cls, 64)
    return "edit" in cls.value.lower() and bool(user32.GetWindowLongW(focus, -16) & ES_PASSWORD)


class _UIA:
    """Asks UI Automation whether the focused element is a password field. It
    covers browsers and modern apps, where classic window styles say nothing.
    Raw COM through ctypes: IUIAutomation::GetFocusedElement (vtable slot 8) and
    IUIAutomationElement::get_CurrentIsPassword (slot 35). Used only on the
    worker thread, only when a shortcut is about to expand."""

    CLSID = "{ff48dba4-60ef-4201-aa87-54103eef594e}"
    IID = "{30cbe57d-d9d0-452a-ab13-7ac5ac4825ee}"

    def __init__(self):
        self.ptr = None
        try:
            ole32 = ctypes.WinDLL("ole32")
            ole32.CoInitializeEx(None, 0x2)                                    # apartment threaded
            clsid, iid = (ctypes.c_byte * 16)(), (ctypes.c_byte * 16)()
            ole32.CLSIDFromString(ctypes.c_wchar_p(self.CLSID), clsid)
            ole32.CLSIDFromString(ctypes.c_wchar_p(self.IID), iid)
            ptr = ctypes.c_void_p()
            if ole32.CoCreateInstance(clsid, None, 1, iid, ctypes.byref(ptr)) == 0:
                self.ptr = ptr
        except OSError:
            self.ptr = None

    @staticmethod
    def _call(ptr, slot, *addresses):
        """Calls COM method `slot` of `ptr`; every argument is a pointer (an address)."""
        vtbl = ctypes.cast(ptr, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
        proto = ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, *([ctypes.c_void_p] * len(addresses)))
        return proto(vtbl[slot])(ptr, *addresses)

    def is_password(self):
        """True, False, or None when it can't tell."""
        if not self.ptr:
            return None
        el = ctypes.c_void_p()
        try:
            if self._call(self.ptr, 8, ctypes.addressof(el)) != 0 or not el:
                return None
            flag = wintypes.BOOL()
            hr = self._call(el, 35, ctypes.addressof(flag))
            self._call(el, 2)                                                  # Release
            return bool(flag.value) if hr == 0 else None
        except (OSError, ValueError):
            return None


SCAN = {VK_BACK: 0x0E, VK_TAB: 0x0F, VK_RETURN: 0x1C, VK_SHIFT: 0x2A, VK_LEFT: 0x4B, VK_DELETE: 0x53}     # real scan codes: some apps ignore keys without one


def _key(vk=0, scan=0, flags=0):
    if vk and not scan:
        scan = SCAN.get(vk, 0)
    return INPUT(type=1, u=_INPUTUNION(ki=KEYBDINPUT(wVk=vk, wScan=scan, dwFlags=flags, time=0, dwExtraInfo=MARK)))


def taps(vk, n):
    """Press and release a key n times (arrows and Delete are extended keys)."""
    f = KEYEVENTF_EXTENDEDKEY if vk in (VK_LEFT, VK_DELETE) else 0
    return [_key(vk, flags=f), _key(vk, flags=f | KEYEVENTF_KEYUP)] * n


def steps(text):
    """Caret steps across typed text: a new line is one step."""
    # shortcut: one step per code point, so emoji joined with ZWJ or skin tones count too many; fine for ordinary text
    return len(text.replace("\r\n", "\n"))


ASK = re.compile(r"\{ask:([^{}]{1,40})\}")                      # {ask:Name}: asked for when expanding
MARKERS = re.compile(r"(\{cursor\}|\{clipboard\}|\{ask:[^{}]{1,40}\})")
MAX_FIELDS = 10                                                  # what fits in the box; more stay as written


def ask_fields(text):
    """The names a snippet asks for, in order, each once."""
    return list(dict.fromkeys(n.strip() for n in ASK.findall(text) if n.strip()))[:MAX_FIELDS]


def match_case(text, typed):
    """/HI types the text in capitals, /Hi with a capital first letter, /hi as it is."""
    letters = [c for c in typed if c.isalpha()]
    parts = MARKERS.split(text)                              # never change the markers themselves
    if len(letters) > 1 and all(c.isupper() for c in letters):
        parts = [p if MARKERS.fullmatch(p) else p.upper() for p in parts]
    elif letters and letters[0].isupper():
        for n, p in enumerate(parts):
            if MARKERS.fullmatch(p):
                continue
            i = next((i for i, c in enumerate(p) if c.isalpha()), None)
            if i is not None:
                parts[n] = p[:i] + p[i].upper() + p[i + 1:]
                break
    return "".join(parts)


def plan(text, trigger, clip="", values=None):
    """(text to type, Left presses after it), with {cursor}, {clipboard} and {ask:...} applied.
    Copied and filled-in text goes in last, in one pass, so braces inside it are typed as they are."""
    def put(part):
        return MARKERS.sub(lambda m: clip if m[0] == CLIPBOARD else "" if m[0] == CURSOR
                           else (values or {}).get(m[0][5:-1].strip(), m[0]), part)

    before, found, after = text.partition(CURSOR)
    if not found:
        return put(before) + TRIGGER_TEXT[trigger], 0
    after = put(after)
    return put(before) + after, steps(after)         # with a cursor the trigger Space is dropped


def keystrokes(text, backspaces=0):
    """The INPUT events that delete `backspaces` characters and type `text`."""
    ev = taps(VK_BACK, backspaces)
    for ch in text.replace("\r\n", "\n").replace("\r", "\n"):
        if ch == "\n":                                     # Shift+Enter: a new line, not "send"
            ev += [_key(VK_SHIFT), _key(VK_RETURN), _key(VK_RETURN, flags=KEYEVENTF_KEYUP),
                   _key(VK_SHIFT, flags=KEYEVENTF_KEYUP)]
        elif ch == "\t":
            ev += [_key(VK_TAB), _key(VK_TAB, flags=KEYEVENTF_KEYUP)]
        else:
            data = ch.encode("utf-16-le")
            for i in range(0, len(data), 2):               # characters outside the BMP: two units
                unit = int.from_bytes(data[i:i + 2], "little")
                ev += [_key(scan=unit, flags=KEYEVENTF_UNICODE),
                       _key(scan=unit, flags=KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]
    return ev


def send(events, chunk=16, pause=0.004):
    """Sends events in small chunks with a short pause, so apps that handle keys
    and Unicode characters on different paths (the new Notepad, browsers) keep
    them in order. Returns how many went through."""
    sent = 0
    for i in range(0, len(events), chunk):
        part = events[i:i + chunk]
        arr = (INPUT * len(part))(*part)
        sent += user32.SendInput(len(part), arr, ctypes.sizeof(INPUT))
        if i + chunk < len(events):
            time.sleep(pause)
    return sent


def read_clipboard():
    """The text on the clipboard, or "". Called only for a snippet that has {clipboard}."""
    if not IS_WINDOWS:
        return ""
    u, k = ctypes.WinDLL("user32"), ctypes.WinDLL("kernel32")
    u.GetClipboardData.restype = k.GlobalLock.restype = ctypes.c_void_p
    k.GlobalLock.argtypes = k.GlobalUnlock.argtypes = [ctypes.c_void_p]
    for _ in range(5):                      # another program may hold the clipboard for a moment
        if u.OpenClipboard(None):
            break
        time.sleep(0.02)
    else:
        return ""
    try:
        handle = u.GetClipboardData(13)     # CF_UNICODETEXT
        data = k.GlobalLock(handle) if handle else None
        if not data:
            return ""
        try:
            return ctypes.wstring_at(data)[:MAX_CLIPBOARD]
        finally:
            k.GlobalUnlock(handle)
    finally:
        u.CloseClipboard()


class Matcher:
    """The typing buffer and shortcut matching, kept separate from Windows so it can be tested."""

    def __init__(self):
        self.table = {}            # lower-case shortcut -> snippet id (set from the main thread)
        self.lengths = []          # distinct shortcut lengths, longest first
        self.keep = 2
        self.buf = ""
        self.clean = True          # False once older characters were dropped: the start isn't a word start

    def load(self, table):
        lengths = sorted({len(k) for k in table}, reverse=True)
        self.table, self.lengths = dict(table), lengths
        self.keep = (lengths[0] if lengths else 1) + 1
        self.reset()

    def reset(self, boundary=False):
        self.buf = " " if boundary else ""
        self.clean = True

    def feed(self, ch):
        buf = self.buf + ch
        if len(buf) > self.keep:
            buf, self.clean = buf[-self.keep:], False
        self.buf = buf

    def back(self):
        self.buf = self.buf[:-1]
        if not self.buf:
            self.clean = False         # the boundary itself was deleted: what is before it is unknown

    def match(self):
        """(shortcut, id) when the buffer ends with a shortcut at a word start."""
        low = self.buf.lower()
        for n in self.lengths:
            if len(low) < n:
                continue
            sid = self.table.get(low[-n:])
            if sid is not None and ((len(low) == n and self.clean) or (len(low) > n and low[-n - 1] in BOUNDARY)):
                return low[-n:], sid
        return None


class Expander:
    """Owns the hook thread and the typing worker. `resolve(id, typed)` returns the text
    to type (dynamic values filled in) or None; `on_expanded(id, ok)` reports back.
    Both are called on the worker thread."""

    def __init__(self, resolve, on_expanded, log=lambda m: None):
        self.resolve, self.on_expanded, self.log = resolve, on_expanded, log
        self.ask = None            # ask(title, names, hwnd, done) shows the fill-in box; done(values or None)
        self.matcher = Matcher()
        self.triggers = {"space"}
        self.excluded = set(DEFAULT_EXCLUDED)
        self.check_password = True
        self._self_elevated = None
        self._thread = self._worker = None
        self._tid = None
        self._hook = self._mhook = None
        self._proc = self._mproc = None
        self._jobs = queue.Queue()
        self._fg = None
        self._fg_ok = False
        self._seen = 0             # user key presses so far: an expansion can be undone only if none came after it
        self._undo = None          # (window, shortcut as typed, steps left of the caret, steps right of it)
        self.running = False
        self.error = None

    # Configuration (main thread) -------------------------------------------------

    def configure(self, table, triggers, excluded, check_password):
        self.matcher.load(table)
        self.triggers = set(triggers)
        self.excluded = {e.strip().lower() for e in excluded if e.strip()}
        self.check_password = bool(check_password)
        self._fg = None                    # re-check the current window with the new list

    # Lifecycle ---------------------------------------------------------------------

    def start(self):
        if self.running or not IS_WINDOWS:
            if not IS_WINDOWS:
                self.error = "Text expansion needs Windows."
            return self.running
        ready = threading.Event()
        self._thread = threading.Thread(target=self._hook_loop, args=(ready,), daemon=True, name="hook")
        self._thread.start()
        ready.wait(3)
        if self.running:
            self._start_worker()
        return self.running

    def _start_worker(self):
        if self._worker is None or not self._worker.is_alive():
            self._worker = threading.Thread(target=self._work, daemon=True, name="typer")
            self._worker.start()

    def insert(self, sid, hwnd):
        """Quick search picked a snippet: type it into `hwnd`. Works while expansion is off."""
        self._start_worker()
        self._jobs.put(("insert", sid, hwnd))

    def stop(self):
        if self._tid:
            user32.PostThreadMessageW(self._tid, WM_QUIT, 0, 0)
        if self._thread:
            self._thread.join(2)
        self._thread = None
        self.running = False

    def shutdown(self):
        self.stop()
        self._jobs.put(None)

    # Hook thread -------------------------------------------------------------------

    def _hook_loop(self, ready):
        self._tid = kernel32.GetCurrentThreadId()
        self._proc = HOOKPROC(self._on_hook)
        self._hook = user32.SetWindowsHookExW(WH_KEYBOARD_LL, self._proc, kernel32.GetModuleHandleW(None), 0)
        if not self._hook:
            self.error = f"Windows refused the keyboard hook (error {ctypes.get_last_error()})."
            ready.set()
            return
        # A click can move the caret, so it clears what was typed (clicks only; nothing else is read).
        self._mproc = HOOKPROC(self._on_mouse)
        self._mhook = user32.SetWindowsHookExW(WH_MOUSE_LL, self._mproc, kernel32.GetModuleHandleW(None), 0)
        self.running, self.error = True, None
        ready.set()
        msg = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            pass
        user32.UnhookWindowsHookEx(self._hook)
        if self._mhook:
            user32.UnhookWindowsHookEx(self._mhook)
        self._hook = self._mhook = self._tid = None
        self.running = False

    def _on_mouse(self, code, wparam, lparam):
        if code == 0 and wparam in MOUSE_DOWN:
            self.matcher.reset()
            self._undo = None
        return user32.CallNextHookEx(None, code, wparam, lparam)

    def _on_hook(self, code, wparam, lparam):
        try:
            if code == 0 and wparam in (WM_KEYDOWN, WM_SYSKEYDOWN):
                kb = ctypes.cast(lparam, ctypes.POINTER(KBDLLHOOKSTRUCT)).contents
                if kb.dwExtraInfo != MARK:
                    self._seen += 1
                    if self._key(kb.vkCode, kb.scanCode):
                        return 1                                                   # swallow the trigger key
        except Exception as e:                                                 # never break typing
            self.log(f"Text Expander hook: {type(e).__name__}: {e}")
        return user32.CallNextHookEx(None, code, wparam, lparam)

    def _window_ok(self, hwnd):
        pid = wintypes.DWORD()
        if IS_WINDOWS and isinstance(hwnd, int):
            user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
            if pid.value == os.getpid():                   # the quick search box is ours
                return False
        name, elevated = window_info(hwnd)
        if name is None or name in ALWAYS_SKIP or name in self.excluded:
            return False
        if self._self_elevated is None:
            self._self_elevated = bool(_elevated(kernel32.GetCurrentProcess()))
        # Windows blocks typing into admin windows; an unreadable token usually means one.
        return self._self_elevated or elevated is False

    def _key(self, vk, scan):
        """Runs inside the hook: must be quick. True means swallow this key."""
        m = self.matcher
        if vk in MODIFIERS or not m.table:
            return False
        hwnd = user32.GetForegroundWindow()
        if hwnd != self._fg:
            self._fg, self._fg_ok = hwnd, self._window_ok(hwnd)
            m.reset()
        if not self._fg_ok:
            return False
        undo, self._undo = self._undo, None                                    # only the very next key can undo
        ctrl, alt = _down(VK_CONTROL), _down(VK_MENU)
        if _down(VK_LWIN) or _down(VK_RWIN) or (ctrl != alt):                  # a shortcut, not typing (Ctrl+Alt = AltGr)
            m.reset()
            return False
        packet = None
        if vk == VK_PACKET:
            packet = chr(scan & 0xFFFF)
            vk = PACKET_KEYS.get(packet, vk)
        if vk == VK_BACK:
            if undo and undo[0] == hwnd:
                self._jobs.put(("undo", undo))
                m.reset()
                m.clean = False                        # the restored shortcut is on screen: this isn't a word start
                return True
            m.back()
            return False
        trigger = TRIGGER_KEYS.get(vk)
        if trigger:
            shift = _down(VK_SHIFT)
            hit = m.match() if trigger in self.triggers and not (shift and trigger != "space") else None
            typed = m.buf[-len(hit[0]):] if hit else ""
            m.reset(boundary=True)
            if hit and not classic_password_box(hwnd):
                self._jobs.put(("expand", hit, typed, trigger, hwnd, self._seen))
                return True
            return False
        if vk in NAVIGATION:
            m.reset()
            return False
        ch = packet if packet is not None else self._char(vk, scan, hwnd, ctrl and alt)
        if ch:
            m.feed(ch)
        else:
            m.reset()
        return False

    def _char(self, vk, scan, hwnd, altgr):
        state = (ctypes.c_ubyte * 256)()
        if _down(VK_SHIFT):
            state[VK_SHIFT] = 0x80
        if altgr:
            state[VK_CONTROL] = state[VK_MENU] = 0x80
        buf = ctypes.create_unicode_buffer(8)
        layout = user32.GetKeyboardLayout(user32.GetWindowThreadProcessId(hwnd, None))
        n = user32.ToUnicodeEx(vk, scan, state, buf, 8, 0x4, layout)          # 0x4: leave dead-key state alone
        return buf.value[:n] if n > 0 else ""

    # Worker thread -----------------------------------------------------------------

    def _work(self):
        uia = None
        while True:
            job = self._jobs.get()
            if job is None:
                return
            if job[0] == "undo":
                hwnd, typed, left, right = job[1]
                if user32.GetForegroundWindow() == hwnd:
                    time.sleep(0.02)
                    send(taps(VK_DELETE, right) + taps(VK_BACK, left), chunk=2, pause=0.012)
                    time.sleep(0.03)
                    send(keystrokes(typed))
                continue
            if job[0] in ("insert", "filled"):
                if uia is None and IS_WINDOWS:
                    uia = _UIA()
                (self._insert if job[0] == "insert" else self._filled)(*job[1:], uia)
                continue
            _, (shortcut, sid), typed, trigger, hwnd, seen = job
            text = self.resolve(sid, typed)
            if self.check_password and IS_WINDOWS:
                if uia is None:
                    uia = _UIA()
                if uia.is_password():
                    text = None
            names = ask_fields(text) if text is not None else []
            if text is None or user32.GetForegroundWindow() != hwnd or (names and not self.ask):
                send(keystrokes({"space": " ", "tab": "\t", "enter": ""}[trigger]) if trigger != "enter"
                     else [_key(VK_RETURN), _key(VK_RETURN, flags=KEYEVENTF_KEYUP)])   # give the key back
                self.on_expanded(sid, False)
                continue
            self._wait_up(trigger)
            if names:                                       # the shortcut stays on screen until the box is filled
                self._ask(shortcut, names, sid, text, trigger, hwnd, shortcut, typed)
                continue
            self._type(sid, text, trigger, hwnd, shortcut, typed, seen)

    def _wait_up(self, trigger):
        vk = {"space": VK_SPACE, "tab": VK_TAB, "enter": VK_RETURN}.get(trigger)
        end = time.monotonic() + 0.25
        while vk and _down(vk) and time.monotonic() < end:   # wait for the trigger key to come back up
            time.sleep(0.005)

    def _ask(self, title, names, *job):
        def done(values):                                    # called on the box's thread
            if values is not None:                           # cancelled: leave everything as it is
                self._jobs.put(("filled", *job, values))
        self.ask(title, names, job[3], done)

    def _type(self, sid, text, trigger, hwnd, shortcut, typed, seen, values=None):
        """Erases the shortcut (none for quick search) and types the snippet."""
        text, back = plan(text, trigger, read_clipboard() if CLIPBOARD in text else "", values)
        events = keystrokes(text)
        ok = True
        if shortcut:
            time.sleep(0.02)                                 # let the app take the last letter
            ok = send(keystrokes("", backspaces=len(shortcut)), chunk=2, pause=0.012)   # one Backspace at a time
            ok = ok == 2 * len(shortcut)
            time.sleep(0.03)                      # let the app finish deleting before the text arrives
        ok = ok and send(events) == len(events)
        if ok and back:
            time.sleep(0.03)
            ok = send(taps(VK_LEFT, back), chunk=2, pause=0.012) == 2 * back
        if ok and typed and self._seen == seen:              # nothing typed meanwhile: Backspace may undo it
            self._undo = (hwnd, typed, steps(text) - back, back)
        self.on_expanded(sid, ok)

    def _settle(self, hwnd, uia):
        """Waits for the app to be back in front; False (with a beep) if nothing may be typed there."""
        end = time.monotonic() + 0.8
        while (user32.GetForegroundWindow() != hwnd or any(map(_down, (VK_CONTROL, VK_MENU, VK_SHIFT, VK_RETURN)))) \
                and time.monotonic() < end:
            time.sleep(0.01)
        time.sleep(0.08)                                   # let the app put the caret back
        if (user32.GetForegroundWindow() != hwnd or not self._window_ok(hwnd)
                or classic_password_box(hwnd) or (uia and uia.is_password())):
            user32.MessageBeep(0x30)                       # same places as typing: never forced in
            return False
        return True

    def _filled(self, sid, text, trigger, hwnd, shortcut, typed, values, uia):
        if not self._settle(hwnd, uia):
            return self.on_expanded(sid, False)
        self._type(sid, text, trigger, hwnd, shortcut, typed, self._seen, values)

    def _insert(self, sid, hwnd, uia):
        text = self.resolve(sid, None) if self._settle(hwnd, uia) else None
        names = ask_fields(text) if text is not None else []
        if text is None or (names and not self.ask):
            return self.on_expanded(sid, False)
        if names:
            return self._ask("Fill in", names, sid, text, "insert", hwnd, "", "")
        self._type(sid, text, "insert", hwnd, "", "", self._seen)
