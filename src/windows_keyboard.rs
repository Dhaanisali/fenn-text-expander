use crate::store::fill_date_tokens;
use crate::windows_desk::DeskHandle;
use crate::windows_input::{INJECTED_MARKER, send_checked, send_text, virtual_taps};
use crate::windows_target::{NativeUndo, PasswordCheck, Target};
use crate::{Matcher, Trigger, ask_fields, match_case, plan_expansion};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::ops::Range;
use std::ptr::null_mut;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, Sender},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const PAUSE: Duration = Duration::from_millis(12);

#[derive(Clone, PartialEq)]
pub struct Snippet {
    pub template: String,
    pub shortcut: String,
}

#[derive(Clone, PartialEq)]
pub struct Config {
    pub settings: Value,
    pub snippets: HashMap<String, Snippet>,
    pub excluded: Vec<String>,
}

struct HookState {
    generation: u64,
    matcher: Matcher,
    window: usize,
    allowed: bool,
    jobs: Sender<Job>,
    shared: Arc<Shared>,
}

struct Shared {
    config: Mutex<(u64, Config)>,
    seen: AtomicU64,
    password_check_ready: AtomicBool,
    stopped: AtomicBool,
    undo: Mutex<Option<Undo>>,
}

struct Undo {
    shortcut: String,
    window: usize,
    seen: u64,
    position: UndoPosition,
}

enum UndoPosition {
    Keys { left: usize, right: usize },
    Native(NativeUndo),
}

enum Job {
    Expand {
        id: String,
        typed: String,
        trigger: Trigger,
        key: u16,
        window: usize,
        seen: u64,
        generation: u64,
    },
    Undo(Undo),
}

thread_local! {
    static HOOK_STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

pub struct Keyboard {
    hook: Option<JoinHandle<()>>,
    worker: Option<JoinHandle<()>>,
    thread_id: u32,
    shared: Arc<Shared>,
}

impl Keyboard {
    pub fn start(
        config: Config,
        expanded: Sender<String>,
        desk: Option<DeskHandle>,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            config: Mutex::new((1, config)),
            seen: AtomicU64::new(0),
            password_check_ready: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            undo: Mutex::new(None),
        });
        let (jobs, receiver) = mpsc::channel();
        let (ready, started) = mpsc::sync_channel(0);
        let state = shared.clone();
        let hook = thread::Builder::new()
            .name("fenn-expander-hook".into())
            .spawn(move || hook_thread(state, jobs, ready))?;
        let thread_id = started.recv().map_err(io::Error::other)??;
        let state = shared.clone();
        let worker = match thread::Builder::new()
            .name("fenn-expander-input".into())
            .spawn(move || {
                let guard = PasswordCheck::open();
                state
                    .password_check_ready
                    .store(guard.is_some(), Ordering::Release);
                while let Ok(job) = receiver.recv() {
                    if let Some(guard) = &guard {
                        process(job, &state, guard, &expanded, desk.as_ref());
                    }
                }
            }) {
            Ok(worker) => worker,
            Err(error) => {
                // A queue exists before the hook reports readiness.
                unsafe {
                    PostThreadMessageW(thread_id, WM_QUIT, 0, 0);
                }
                let _ = hook.join();
                return Err(error);
            }
        };
        Ok(Self {
            hook: Some(hook),
            worker: Some(worker),
            thread_id,
            shared,
        })
    }

    pub fn ready(&self) -> bool {
        self.shared.password_check_ready.load(Ordering::Acquire)
    }

    pub fn configure(&self, config: Config) {
        if let Ok(mut current) = self.shared.config.lock() {
            if current.1 == config {
                return;
            }
            let generation = current.0.wrapping_add(1);
            *current = (generation, config);
        }
        self.shared.seen.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        // The hook and its message queue are owned by thread_id.
        unsafe {
            PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
        }
        if let Some(hook) = self.hook.take() {
            let _ = hook.join();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn hook_thread(shared: Arc<Shared>, jobs: Sender<Job>, ready: mpsc::SyncSender<io::Result<u32>>) {
    HOOK_STATE.with(|slot| {
        *slot.borrow_mut() = Some(HookState {
            generation: 0,
            matcher: Matcher::new(Vec::new()),
            window: 0,
            allowed: false,
            jobs,
            shared,
        })
    });
    // WH_KEYBOARD_LL and WH_MOUSE_LL invoke the callbacks on the installing thread.
    unsafe {
        let mut msg = MSG::default();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        let module = GetModuleHandleW(std::ptr::null());
        let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_callback), module, 0);
        if keyboard.is_null() {
            let _ = ready.send(Err(io::Error::last_os_error()));
            return;
        }
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_callback), module, 0);
        if mouse.is_null() {
            let error = io::Error::last_os_error();
            UnhookWindowsHookEx(keyboard);
            let _ = ready.send(Err(error));
            return;
        }
        if ready.send(Ok(GetCurrentThreadId())).is_ok() {
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        UnhookWindowsHookEx(mouse);
        UnhookWindowsHookEx(keyboard);
    }
}

unsafe extern "system" fn keyboard_callback(code: i32, message: usize, param: isize) -> isize {
    if code == 0 && matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN) && param != 0 {
        // Windows supplies a KBDLLHOOKSTRUCT for these callback messages.
        let info = unsafe { &*(param as *const KBDLLHOOKSTRUCT) };
        if info.dwExtraInfo != INJECTED_MARKER {
            let handled = HOOK_STATE.with(|slot| {
                slot.try_borrow_mut()
                    .ok()
                    .is_some_and(|mut slot| slot.as_mut().is_some_and(|state| state.key(info)))
            });
            if handled {
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, message, param) }
}

unsafe extern "system" fn mouse_callback(code: i32, message: usize, param: isize) -> isize {
    if code == 0
        && matches!(
            message as u32,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        )
    {
        HOOK_STATE.with(|slot| {
            if let Ok(mut slot) = slot.try_borrow_mut()
                && let Some(state) = slot.as_mut()
            {
                state.matcher.reset(false);
                state.shared.seen.fetch_add(1, Ordering::Relaxed);
            }
        });
    }
    unsafe { CallNextHookEx(null_mut(), code, message, param) }
}

fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

impl HookState {
    fn key(&mut self, info: &KBDLLHOOKSTRUCT) -> bool {
        let seen = self
            .shared
            .seen
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        let Ok(config) = self.shared.config.try_lock() else {
            self.matcher.reset(false);
            return false;
        };
        if self.generation != config.0 {
            self.generation = config.0;
            self.window = 0;
            self.matcher = Matcher::new(
                config
                    .1
                    .snippets
                    .iter()
                    .map(|(id, snippet)| (snippet.shortcut.clone(), id.clone()))
                    .collect(),
            );
        }
        if config.1.settings["enabled"] != true
            || config.1.snippets.is_empty()
            || !self.shared.password_check_ready.load(Ordering::Acquire)
        {
            return false;
        }
        let window = unsafe { GetForegroundWindow() } as usize;
        if window == 0 || window != self.window {
            self.window = window;
            self.allowed = Target::foreground(&config.1.excluded)
                .is_some_and(|target| target.window_key() == window);
            self.matcher.reset(false);
        }
        if !self.allowed {
            return false;
        }
        let vk = info.vkCode as u16;
        let control = down(VK_CONTROL);
        let alt = down(VK_MENU);
        if matches!(
            vk,
            VK_CONTROL | VK_SHIFT | VK_MENU | VK_CAPITAL | VK_NUMLOCK | VK_SCROLL | 0xA0..=0xA5
        ) {
            return false;
        }
        if down(VK_LWIN) || down(VK_RWIN) || control != alt {
            self.matcher.reset(false);
            return false;
        }
        if vk == VK_BACK {
            if let Ok(mut undo) = self.shared.undo.try_lock()
                && undo.as_ref().is_some_and(|entry| {
                    entry.window == window && entry.seen.wrapping_add(1) == seen
                })
                && let Some(entry) = undo.take()
            {
                self.matcher.reset(false);
                return self.jobs.send(Job::Undo(entry)).is_ok();
            }
            self.matcher.backspace();
            return false;
        }
        let trigger = match vk {
            VK_SPACE => Some(("space", Trigger::Space)),
            VK_TAB => Some(("tab", Trigger::Tab)),
            VK_RETURN => Some(("enter", Trigger::Enter)),
            _ => None,
        };
        if let Some((name, trigger)) = trigger {
            let enabled = config.1.settings["triggers"]
                .as_array()
                .is_some_and(|triggers| triggers.iter().any(|value| value == name));
            let hit = if enabled && (vk == VK_SPACE || !down(VK_SHIFT)) {
                self.matcher.matched().map(|(shortcut, id)| {
                    let typed = self
                        .matcher
                        .buffer
                        .iter()
                        .rev()
                        .take(shortcut.chars().count())
                        .copied()
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect();
                    (id.to_owned(), typed)
                })
            } else {
                None
            };
            self.matcher.reset(true);
            if let Some((id, typed)) = hit {
                // Verify the process and classic edit field before consuming a trigger.
                if Target::foreground(&config.1.excluded)
                    .is_some_and(|target| target.window_key() == window)
                {
                    return self
                        .jobs
                        .send(Job::Expand {
                            id,
                            typed,
                            trigger,
                            key: vk,
                            window,
                            seen,
                            generation: config.0,
                        })
                        .is_ok();
                }
            }
            return false;
        }
        if matches!(vk,0x21..=0x2E|VK_ESCAPE|0x70..=0x87) {
            self.matcher.reset(false);
            return false;
        }
        let mut text = [0_u16; 8];
        let length = if vk == VK_PACKET {
            text[0] = info.scanCode as u16;
            1
        } else {
            let mut state = [0_u8; 256];
            if down(VK_SHIFT) {
                state[VK_SHIFT as usize] = 0x80;
            }
            if alt {
                state[VK_CONTROL as usize] = 0x80;
                state[VK_MENU as usize] = 0x80;
            }
            // The flag keeps decoding from changing the keyboard layout's dead-key state.
            unsafe {
                let id = GetWindowThreadProcessId(window as _, null_mut());
                ToUnicodeEx(
                    info.vkCode,
                    info.scanCode,
                    state.as_ptr(),
                    text.as_mut_ptr(),
                    text.len() as i32,
                    4,
                    GetKeyboardLayout(id),
                )
            }
        };
        if length > 0 {
            for key in char::decode_utf16(text[..length as usize].iter().copied()).flatten() {
                self.matcher.feed(key);
            }
        } else {
            self.matcher.reset(false);
        }
        false
    }
}

fn process(
    job: Job,
    shared: &Shared,
    guard: &PasswordCheck,
    expanded: &Sender<String>,
    desk: Option<&DeskHandle>,
) {
    if shared.stopped.load(Ordering::Acquire) {
        return;
    }
    match job {
        Job::Undo(entry) => {
            let Ok(config) = shared.config.lock() else {
                return;
            };
            let Some(target) = Target::foreground(&config.1.excluded)
                .filter(|target| target.window_key() == entry.window)
            else {
                return;
            };
            drop(config);
            if !guard.allows_insertion(&target) {
                return;
            }
            match entry.position {
                UndoPosition::Native(undo) => {
                    if !target.restore_native(undo, &entry.shortcut) {
                        send_checked(&virtual_taps(VK_BACK, 1), &target, 2, PAUSE);
                    }
                }
                UndoPosition::Keys { left, right } => {
                    if send_checked(&virtual_taps(VK_DELETE, right), &target, 2, PAUSE)
                        && send_checked(&virtual_taps(VK_BACK, left), &target, 2, PAUSE)
                    {
                        // Let the editor process the deletions before restoring the shortcut.
                        thread::sleep(Duration::from_millis(30));
                        send_text(&entry.shortcut, &target, PAUSE);
                    }
                }
            }
        }
        Job::Expand {
            id,
            typed,
            trigger,
            key,
            window,
            seen,
            generation,
        } => {
            let (target, text) = {
                let Ok(config) = shared.config.lock() else {
                    return;
                };
                let Some(target) = Target::foreground(&config.1.excluded)
                    .filter(|target| target.window_key() == window)
                else {
                    return;
                };
                let text = if config.0 == generation {
                    config.1.snippets.get(&id).map(|snippet| {
                        let text = fill_date_tokens(
                            &snippet.template,
                            &config.1.settings,
                            chrono::Local::now().naive_local(),
                        );
                        if typed != snippet.shortcut {
                            match_case(&text, &typed)
                        } else {
                            text
                        }
                    })
                } else {
                    None
                };
                (target, text)
            };
            let start = Instant::now();
            while down(key) && start.elapsed() < Duration::from_millis(250) {
                thread::sleep(Duration::from_millis(5));
            }
            let Some(template) = text.filter(|_| {
                shared.seen.load(Ordering::Relaxed) == seen && guard.allows_insertion(&target)
            }) else {
                send_checked(&virtual_taps(key, 1), &target, 2, PAUSE);
                return;
            };
            let names = ask_fields(&template);
            let answered = !names.is_empty();
            let answers = if answered {
                let Some(values) = ask(desk, typed.clone(), names, window, || {
                    shared.stopped.load(Ordering::Acquire)
                }) else {
                    return;
                };
                if !settle(&target, guard) {
                    return;
                }
                values
            } else {
                HashMap::new()
            };
            let seen = if answered {
                shared.seen.load(Ordering::Relaxed)
            } else {
                seen
            };
            let clipboard = if template.contains("{clipboard}") {
                clipboard_text()
            } else {
                String::new()
            };
            let expansion = plan_expansion(&template, trigger, &clipboard, &answers);
            if shared.stopped.load(Ordering::Acquire)
                || shared.seen.load(Ordering::Relaxed) != seen
                || !guard.allows_insertion(&target)
            {
                return;
            }
            thread::sleep(Duration::from_millis(20));
            if !send_checked(
                &virtual_taps(VK_BACK, typed.chars().count()),
                &target,
                2,
                PAUSE,
            ) {
                return;
            }
            thread::sleep(Duration::from_millis(30));
            let Ok(native) = insert_expansion(&target, &expansion.text) else {
                return;
            };
            if expansion.caret_left > 0 {
                thread::sleep(Duration::from_millis(30));
                if !send_checked(
                    &virtual_taps(VK_LEFT, expansion.caret_left),
                    &target,
                    2,
                    PAUSE,
                ) {
                    return;
                }
            }
            let position = if let Some(span) = native {
                if expansion.caret_left > 0 {
                    thread::sleep(Duration::from_millis(30));
                }
                target.native_undo(span).map(UndoPosition::Native)
            } else {
                let chars = expansion.text.replace("\r\n", "\n").chars().count();
                Some(UndoPosition::Keys {
                    left: chars.saturating_sub(expansion.caret_left),
                    right: expansion.caret_left,
                })
            };
            if let Some(position) = position
                && shared.seen.load(Ordering::Relaxed) == seen
                && let Ok(mut undo) = shared.undo.lock()
            {
                *undo = Some(Undo {
                    shortcut: typed,
                    window,
                    seen,
                    position,
                });
            }
            let _ = expanded.send(id);
        }
    }
}

fn insert_expansion(target: &Target, text: &str) -> Result<Option<Range<usize>>, ()> {
    let native = target.insert_native(text)?;
    if native.is_some() || send_text(text, target, PAUSE) {
        Ok(native)
    } else {
        Err(())
    }
}

pub(crate) fn clipboard_text() -> String {
    // CF_UNICODETEXT exposes a locked UTF-16 allocation. Limit the read to its size.
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return String::new();
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        let text = if handle.is_null() {
            String::new()
        } else {
            let ptr = GlobalLock(handle).cast::<u16>();
            if ptr.is_null() {
                String::new()
            } else {
                let size = (GlobalSize(handle) / 2).min(40000);
                let units = std::slice::from_raw_parts(ptr, size);
                let end = units.iter().position(|unit| *unit == 0).unwrap_or(size);
                let value = String::from_utf16_lossy(&units[..end])
                    .chars()
                    .take(20000)
                    .collect();
                GlobalUnlock(handle);
                value
            }
        };
        CloseClipboard();
        text
    }
}

fn settle(target: &Target, guard: &PasswordCheck) -> bool {
    let start = Instant::now();
    while (!target.is_current()
        || [VK_CONTROL, VK_MENU, VK_SHIFT, VK_RETURN]
            .into_iter()
            .any(down))
        && start.elapsed() < Duration::from_millis(800)
    {
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(Duration::from_millis(80));
    target.is_current() && guard.allows_insertion(target)
}

fn ask(
    desk: Option<&DeskHandle>,
    title: String,
    names: Vec<&str>,
    window: usize,
    stopped: impl Fn() -> bool,
) -> Option<HashMap<String, String>> {
    let receiver = desk?.ask(
        title,
        names.into_iter().map(str::to_owned).collect(),
        window,
    )?;
    while !stopped() {
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
    None
}

pub fn insert_selected(
    id: String,
    window: usize,
    template: String,
    excluded: Vec<String>,
    desk: DeskHandle,
    expanded: Sender<String>,
) {
    let _ = thread::Builder::new()
        .name("fenn-expander-quick-insert".into())
        .spawn(move || {
            let start = Instant::now();
            let target = loop {
                if let Some(target) =
                    Target::foreground(&excluded).filter(|target| target.window_key() == window)
                {
                    break target;
                }
                if start.elapsed() >= Duration::from_millis(800) {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            };
            let Some(guard) = PasswordCheck::open() else {
                return;
            };
            if !settle(&target, &guard) {
                return;
            }
            let names = ask_fields(&template);
            let answers = if names.is_empty() {
                HashMap::new()
            } else {
                let Some(values) = ask(Some(&desk), "Fill in".into(), names, window, || false)
                else {
                    return;
                };
                if !settle(&target, &guard) {
                    return;
                }
                values
            };
            let clipboard = if template.contains("{clipboard}") {
                clipboard_text()
            } else {
                String::new()
            };
            let expansion = plan_expansion(&template, Trigger::Insert, &clipboard, &answers);
            if !guard.allows_insertion(&target)
                || insert_expansion(&target, &expansion.text).is_err()
            {
                return;
            }
            if expansion.caret_left > 0 {
                thread::sleep(Duration::from_millis(30));
                if !send_checked(
                    &virtual_taps(VK_LEFT, expansion.caret_left),
                    &target,
                    2,
                    PAUSE,
                ) {
                    return;
                }
            }
            let _ = expanded.send(id);
        });
}
