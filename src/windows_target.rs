use std::ffi::c_void;
use std::mem::size_of;
use std::ops::Range;
use std::ptr::{NonNull, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Controls::{EM_GETLIMITTEXT, EM_GETSEL, EM_REPLACESEL, EM_SETSEL};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ES_LOWERCASE, ES_MULTILINE, ES_NUMBER, ES_PASSWORD,
    ES_READONLY, ES_UPPERCASE, GUITHREADINFO, GWL_STYLE, GetClassNameW, GetForegroundWindow,
    GetGUIThreadInfo, GetWindowLongW, GetWindowThreadProcessId, IsWindowUnicode,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT, SendMessageTimeoutW, WM_GETTEXTLENGTH,
};
use windows_sys::core::GUID;

const ALWAYS_SKIP: &[&str] = &[
    "fenn.exe",
    "credentialuibroker.exe",
    "logonui.exe",
    "consent.exe",
    "lockapp.exe",
    "keepass.exe",
    "keepassxc.exe",
    "1password.exe",
    "bitwarden.exe",
    "lastpass.exe",
    "dashlane.exe",
    "enpass.exe",
    "proton pass.exe",
];

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // Only handles returned successfully by the system are wrapped.
        unsafe { CloseHandle(self.0) };
    }
}

pub struct Target {
    window: HWND,
    focus: HWND,
    pid: u32,
}

pub(crate) struct NativeUndo {
    control: usize,
    span: Range<usize>,
    caret: usize,
    length: usize,
}

impl Target {
    pub fn foreground(excluded: &[String]) -> Option<Self> {
        // These calls use stack-allocated Win32 output buffers.
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null() {
                return None;
            }
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(window, &mut pid);
            if thread == 0 || pid == 0 || pid == GetCurrentProcessId() {
                return None;
            }
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return None;
            }
            let process = OwnedHandle(process);
            let mut name = [0_u16; 520];
            let mut length = name.len() as u32;
            if QueryFullProcessImageNameW(process.0, 0, name.as_mut_ptr(), &mut length) == 0 {
                return None;
            }
            let path = String::from_utf16_lossy(&name[..length as usize]);
            let executable = path.rsplit(['\\', '/']).next()?.to_lowercase();
            if ALWAYS_SKIP.contains(&executable.as_str())
                || excluded
                    .iter()
                    .any(|item| item.eq_ignore_ascii_case(&executable))
            {
                return None;
            }

            let mut token = null_mut();
            if OpenProcessToken(process.0, TOKEN_QUERY, &mut token) == 0 {
                return None;
            }
            let token = OwnedHandle(token);
            let mut elevation = TOKEN_ELEVATION::default();
            let mut returned = 0;
            if GetTokenInformation(
                token.0,
                TokenElevation,
                (&mut elevation as *mut TOKEN_ELEVATION).cast(),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut returned,
            ) == 0
                || elevation.TokenIsElevated != 0
            {
                return None;
            }
            let focus = focused_window(thread)?;
            let class = window_class(focus)?;
            if class.contains("edit")
                && GetWindowLongW(focus, GWL_STYLE) as u32 & ES_PASSWORD as u32 != 0
            {
                return None;
            }
            Some(Self { window, focus, pid })
        }
    }

    pub(crate) fn window_key(&self) -> usize {
        self.window as usize
    }

    pub fn is_current(&self) -> bool {
        // Checking the window and the focused control prevents sending text across a focus change.
        unsafe {
            if GetForegroundWindow() != self.window {
                return false;
            }
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(self.window, &mut pid);
            pid == self.pid && focused_window(thread) == Some(self.focus)
        }
    }

    pub(crate) fn insert_native(&self, text: &str) -> Result<Option<Range<usize>>, ()> {
        if text.len() < 32 || text.contains('\0') || !self.is_current() {
            return Ok(None);
        }
        if !matches!(
            window_class(self.focus).as_deref(),
            Some("edit" | "richedit20w" | "richedit50w" | "richeditd2dpt")
        ) {
            return Ok(None);
        }
        // Use the built-in edit control only if it can accept the literal Unicode text.
        let style = unsafe { GetWindowLongW(self.focus, GWL_STYLE) } as u32;
        if style & ES_MULTILINE as u32 == 0
            || style & (ES_READONLY | ES_PASSWORD | ES_NUMBER | ES_UPPERCASE | ES_LOWERCASE) as u32
                != 0
            || unsafe { IsWindowEnabled(self.focus) == 0 || IsWindowUnicode(self.focus) == 0 }
        {
            return Ok(None);
        }
        let encoded: Vec<_> = text.encode_utf16().chain([0]).collect();
        let (Some(length), Some(limit), Some(selection)) = (
            self.edit_message(WM_GETTEXTLENGTH, 0, 0),
            self.edit_message(EM_GETLIMITTEXT, 0, 0),
            self.edit_selection(),
        ) else {
            return Ok(None);
        };
        if length.saturating_add(encoded.len() - 1) > limit {
            return Ok(None);
        }
        if !self.is_current() {
            return Err(());
        }
        // A timed-out insertion may still have run. Do not retry it as keystrokes.
        self.edit_message(EM_REPLACESEL, 1, encoded.as_ptr() as isize)
            .ok_or(())?;
        let caret = self.edit_caret().ok_or(())?;
        if caret <= selection.start {
            return Err(());
        }
        Ok(Some(selection.start..caret))
    }

    pub(crate) fn native_undo(&self, span: Range<usize>) -> Option<NativeUndo> {
        let caret = self.edit_caret()?;
        let length = self.edit_message(WM_GETTEXTLENGTH, 0, 0)?;
        (self.is_current() && (span.start..=span.end).contains(&caret)).then_some(NativeUndo {
            control: self.focus as usize,
            span,
            caret,
            length,
        })
    }

    pub(crate) fn restore_native(&self, undo: NativeUndo, shortcut: &str) -> bool {
        if self.focus as usize != undo.control
            || !self.is_current()
            || self.edit_caret() != Some(undo.caret)
            || self.edit_message(WM_GETTEXTLENGTH, 0, 0) != Some(undo.length)
        {
            return false;
        }
        let encoded: Vec<_> = shortcut.encode_utf16().chain([0]).collect();
        if self
            .edit_message(EM_SETSEL, undo.span.start, undo.span.end as isize)
            .is_some()
            && self.is_current()
            && self.edit_selection() == Some(undo.span)
        {
            self.edit_message(EM_REPLACESEL, 1, encoded.as_ptr() as isize);
        }
        true
    }

    fn edit_caret(&self) -> Option<usize> {
        self.edit_selection().filter(Range::is_empty).map(|range| range.start)
    }

    fn edit_selection(&self) -> Option<Range<usize>> {
        let mut start = u32::MAX;
        let mut end = u32::MAX;
        self.edit_message(
            EM_GETSEL,
            (&mut start as *mut u32) as usize,
            (&mut end as *mut u32) as isize,
        )?;
        (start <= end && end != u32::MAX).then_some(start as usize..end as usize)
    }

    fn edit_message(&self, message: u32, wparam: usize, lparam: isize) -> Option<usize> {
        let mut result = 0;
        let delivered = unsafe {
            SendMessageTimeoutW(
                self.focus,
                message,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                250,
                &mut result,
            )
        };
        (delivered != 0).then_some(result)
    }
}

fn window_class(window: HWND) -> Option<String> {
    let mut name = [0_u16; 64];
    let count = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    (count > 0).then(|| String::from_utf16_lossy(&name[..count as usize]).to_lowercase())
}

fn focused_window(thread: u32) -> Option<HWND> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // The result is read only after GetGUIThreadInfo succeeds.
    let ok = unsafe { GetGUIThreadInfo(thread, &mut info) };
    (thread != 0 && ok != 0 && !info.hwndFocus.is_null()).then_some(info.hwndFocus)
}

struct ComObject(NonNull<c_void>);

impl ComObject {
    fn method(&self, index: usize) -> *const c_void {
        // COM interface pointers point to an instance whose first field is the vtable.
        unsafe { *(*self.0.as_ptr().cast::<*const *const c_void>()).add(index) }
    }
}

impl Drop for ComObject {
    fn drop(&mut self) {
        // IUnknown::Release is slot 2 on every COM interface.
        unsafe {
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(self.method(2));
            release(self.0.as_ptr());
        }
    }
}

pub struct PasswordCheck {
    automation: Option<ComObject>,
}

impl PasswordCheck {
    pub fn open() -> Option<Self> {
        const CLASS: GUID = GUID::from_u128(0xff48dba4_60ef_4201_aa87_54103eef594e);
        const INTERFACE: GUID = GUID::from_u128(0x30cbe57d_d9d0_452a_ab13_7ac5ac4825ee);
        // COM is initialized on the same thread that owns the interface and later releases it.
        unsafe {
            if CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32) < 0 {
                return None;
            }
            let mut object = null_mut();
            let result = CoCreateInstance(
                &CLASS,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &INTERFACE,
                &mut object,
            );
            if result < 0 || object.is_null() {
                CoUninitialize();
                return None;
            }
            Some(Self {
                automation: NonNull::new(object).map(ComObject),
            })
        }
    }

    pub fn allows_insertion(&self, target: &Target) -> bool {
        let Some(automation) = &self.automation else {
            return false;
        };
        if !target.is_current() {
            return false;
        }
        // The scoped UIA interfaces use the same documented vtable methods as the legacy plugin.
        unsafe {
            let focus: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
                std::mem::transmute(automation.method(8));
            let mut element = null_mut();
            if focus(automation.0.as_ptr(), &mut element) < 0 {
                return false;
            }
            let Some(element) = NonNull::new(element).map(ComObject) else {
                return false;
            };
            let is_password: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 =
                std::mem::transmute(element.method(35));
            let mut password = 1;
            is_password(element.0.as_ptr(), &mut password) == 0
                && password == 0
                && target.is_current()
        }
    }
}

impl Drop for PasswordCheck {
    fn drop(&mut self) {
        drop(self.automation.take());
        // Balance the successful initialization in open after the object is released.
        unsafe { CoUninitialize() };
    }
}
