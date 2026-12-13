use crate::windows_keyboard::clipboard_text;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::w;

const FIELD: i32 = 52;
const ROW: i32 = 46;
const FOOT: i32 = 28;
const WIDTH: i32 = 520;
const ROWS: usize = 7;
const COMMAND: u32 = WM_APP + 10;
const CLOSE: u32 = WM_APP + 11;
const FOCUS_GRACE: Duration = Duration::from_millis(800);

pub struct SearchRow {
    pub id: String,
    pub shortcut: String,
    pub preview: String,
    pub color: u32,
    pub query: String,
}

pub enum DeskEvent {
    Pause,
    Pick { id: String, window: usize },
    HotkeysTaken(Vec<String>),
}

type Answers = Option<HashMap<String, String>>;

enum Command {
    Keys(bool, bool),
    Rows(Vec<SearchRow>),
    Ask {
        title: String,
        names: Vec<String>,
        window: usize,
        done: Sender<Answers>,
    },
}

#[derive(Clone)]
pub struct DeskHandle {
    id: u32,
    queue: Sender<Command>,
}

pub struct Desk {
    handle: DeskHandle,
    thread: Option<JoinHandle<()>>,
}

impl DeskHandle {
    fn post(&self, command: Command) -> bool {
        if self.queue.send(command).is_err() {
            return false;
        }
        unsafe { PostThreadMessageW(self.id, COMMAND, 0, 0) != 0 }
    }

    pub fn ask(
        &self,
        title: String,
        names: Vec<String>,
        window: usize,
    ) -> Option<Receiver<Answers>> {
        let (done, receiver) = mpsc::channel();
        self.post(Command::Ask {
            title,
            names,
            window,
            done,
        })
        .then_some(receiver)
    }
}

impl Desk {
    pub fn start(events: Sender<DeskEvent>) -> io::Result<Self> {
        let (queue, commands) = mpsc::channel();
        let (ready, started) = mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("fenn-expander-popups".into())
            .spawn(move || run(commands, events, ready))?;
        let id = started.recv().map_err(io::Error::other)??;
        Ok(Self {
            handle: DeskHandle { id, queue },
            thread: Some(thread),
        })
    }

    pub fn handle(&self) -> DeskHandle {
        self.handle.clone()
    }
    pub fn keys(&self, pause: bool, search: bool) {
        self.handle.post(Command::Keys(pause, search));
    }
    pub fn rows(&self, rows: Vec<SearchRow>) {
        self.handle.post(Command::Rows(rows));
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        unsafe {
            PostThreadMessageW(self.handle.id, WM_QUIT, 0, 0);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum Model {
    Search {
        query: String,
        selection: usize,
    },
    Form {
        title: String,
        names: Vec<String>,
        values: Vec<String>,
        selection: usize,
        done: Sender<Answers>,
    },
}

struct Popup {
    window: HWND,
    target: HWND,
    scale: f64,
    model: Model,
    surrogate: Option<u16>,
    opened: Instant,
}

#[derive(Default)]
struct State {
    popup: Option<Popup>,
    rows: Vec<SearchRow>,
}

thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }

fn hits<'a>(rows: &'a [SearchRow], query: &str) -> Vec<&'a SearchRow> {
    let query = query.trim().to_lowercase();
    rows.iter()
        .filter(|row| row.query.contains(&query))
        .take(ROWS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn popup(model: Model) -> Popup {
        Popup {
            window: null_mut(),
            target: null_mut(),
            scale: 1.0,
            model,
            surrogate: None,
            opened: Instant::now(),
        }
    }

    #[test]
    fn search_filters_and_moves_selection_from_keyboard_input() {
        let rows: Vec<_> = ["hello", "hello again", "thanks"]
            .into_iter()
            .map(|name| SearchRow {
                id: name.into(),
                shortcut: format!("/{name}"),
                preview: String::new(),
                color: 0,
                query: name.into(),
            })
            .collect();
        let mut popup = popup(Model::Search {
            query: String::new(),
            selection: 0,
        });
        for unit in "HELL".encode_utf16() {
            on_char(&mut popup, unit);
        }
        on_key(&mut popup.model, &rows, VK_DOWN);
        let Model::Search { query, selection } = popup.model else {
            unreachable!();
        };
        let results = hits(&rows, &query);
        assert_eq!(results.len(), 2);
        assert_eq!(results[selection].id, "hello again");
    }

    #[test]
    fn fill_in_tracks_each_answer_and_supports_correction() {
        let (done, _receiver) = mpsc::channel();
        let mut popup = popup(Model::Form {
            title: "Fill in".into(),
            names: vec!["Name".into(), "City".into()],
            values: vec![String::new(); 2],
            selection: 0,
            done,
        });
        for unit in "Ada".encode_utf16() {
            on_char(&mut popup, unit);
        }
        on_key(&mut popup.model, &[], VK_TAB);
        for unit in "Kochix".encode_utf16() {
            on_char(&mut popup, unit);
        }
        on_key(&mut popup.model, &[], VK_BACK);
        let Model::Form { names, values, .. } = popup.model else {
            unreachable!();
        };
        let answers = names.into_iter().zip(values).collect();
        let expansion = crate::plan_expansion(
            "Hello {ask:Name} from {ask:City}!",
            crate::Trigger::Insert,
            "",
            &answers,
        );
        assert_eq!(expansion.text, "Hello Ada from Kochi!");
    }
}

fn run(
    commands: Receiver<Command>,
    events: Sender<DeskEvent>,
    ready: mpsc::SyncSender<io::Result<u32>>,
) {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: w!("FennTextExpanderSearchRust"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 && io::Error::last_os_error().raw_os_error() != Some(1410) {
            let _ = ready.send(Err(io::Error::last_os_error()));
            return;
        }
        let mut msg = MSG::default();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        if ready.send(Ok(GetCurrentThreadId())).is_err() {
            return;
        }
        let mut keys = (false, false);
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                COMMAND if msg.hwnd.is_null() => {
                    while let Ok(command) = commands.try_recv() {
                        match command {
                            Command::Keys(pause, search) => {
                                if keys == (pause, search) {
                                    continue;
                                }
                                keys = (pause, search);
                                let mut failed = Vec::new();
                                for (id, wanted, letter, label) in [
                                    (1, pause, b'P', "Ctrl+Alt+Shift+P"),
                                    (2, search, b'F', "Ctrl+Alt+Shift+F"),
                                ] {
                                    UnregisterHotKey(null_mut(), id);
                                    if wanted
                                        && RegisterHotKey(
                                            null_mut(),
                                            id,
                                            MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
                                            letter as u32,
                                        ) == 0
                                    {
                                        failed.push(label.into());
                                    }
                                }
                                let _ = events.send(DeskEvent::HotkeysTaken(failed));
                            }
                            Command::Rows(rows) => STATE.with(|state| {
                                state.borrow_mut().rows = rows;
                            }),
                            Command::Ask {
                                title,
                                names,
                                window,
                                done,
                            } => {
                                finish(false, &events);
                                let target = window as HWND;
                                if target != GetForegroundWindow() || names.is_empty() {
                                    let _ = done.send(None);
                                    continue;
                                }
                                let values = vec![String::new(); names.len()];
                                show(
                                    Model::Form {
                                        title,
                                        names,
                                        values,
                                        selection: 0,
                                        done,
                                    },
                                    target,
                                    instance,
                                );
                            }
                        }
                    }
                }
                CLOSE if msg.hwnd.is_null() => finish(msg.wParam == 1, &events),
                WM_HOTKEY if msg.wParam == 1 => {
                    let _ = events.send(DeskEvent::Pause);
                }
                WM_HOTKEY if msg.wParam == 2 => {
                    if STATE.with(|state| state.borrow().popup.is_some()) {
                        finish(false, &events);
                    } else {
                        show(
                            Model::Search {
                                query: String::new(),
                                selection: 0,
                            },
                            GetForegroundWindow(),
                            instance,
                        );
                    }
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        finish(false, &events);
        UnregisterHotKey(null_mut(), 1);
        UnregisterHotKey(null_mut(), 2);
        UnregisterClassW(w!("FennTextExpanderSearchRust"), instance);
    }
}

fn height(model: &Model) -> i32 {
    FIELD
        + ROW
            * match model {
                Model::Search { .. } => ROWS as i32,
                Model::Form { names, .. } => names.len() as i32,
            }
        + FOOT
}

fn show(model: Model, target: HWND, instance: windows_sys::Win32::Foundation::HINSTANCE) {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if target.is_null()
            || GetMonitorInfoW(
                MonitorFromWindow(target, MONITOR_DEFAULTTONEAREST),
                &mut info,
            ) == 0
        {
            if let Model::Form { done, .. } = model {
                let _ = done.send(None);
            }
            return;
        }
        let scale = (f64::from(GetDpiForWindow(target)) / 96.0).max(1.0);
        let w = (f64::from(WIDTH) * scale) as i32;
        let h = (f64::from(height(&model)) * scale) as i32;
        let work = info.rcWork;
        let x = (work.left + work.right - w) / 2;
        let y = work.top + (work.bottom - work.top - h) / 3;
        let opened = Instant::now();
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("FennTextExpanderSearchRust"),
            w!("Text Expander search"),
            WS_POPUP,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            if let Model::Form { done, .. } = model {
                let _ = done.send(None);
            }
            return;
        }
        STATE.with(|state| {
            state.borrow_mut().popup = Some(Popup {
                window,
                target,
                scale,
                model,
                surrogate: None,
                opened,
            })
        });
        let corner = 2_i32;
        DwmSetWindowAttribute(window, 33, (&corner as *const i32).cast(), 4);
        ShowWindow(window, SW_SHOW);
        focus(window);
        SetTimer(window, 1, 100, None);
    }
}

unsafe fn focus(window: HWND) {
    unsafe {
        SetForegroundWindow(window);
        let front = GetForegroundWindow();
        if front != window && !front.is_null() {
            let other = GetWindowThreadProcessId(front, null_mut());
            let current = GetCurrentThreadId();
            if other != current && AttachThreadInput(other, current, 1) != 0 {
                SetForegroundWindow(window);
                AttachThreadInput(other, current, 0);
            }
        }
    }
}

fn finish(ok: bool, events: &Sender<DeskEvent>) {
    let Some(popup) = STATE.with(|state| state.borrow_mut().popup.take()) else {
        return;
    };
    unsafe {
        if GetForegroundWindow() == popup.window {
            focus(popup.target);
        }
        DestroyWindow(popup.window);
    }
    match popup.model {
        Model::Form {
            names,
            values,
            done,
            ..
        } => {
            let _ = done.send(ok.then(|| names.into_iter().zip(values).collect()));
        }
        Model::Search { query, selection } if ok => STATE.with(|state| {
            if let Some(item) = hits(&state.borrow().rows, &query).get(selection) {
                let _ = events.send(DeskEvent::Pick {
                    id: item.id.clone(),
                    window: popup.target as usize,
                });
            }
        }),
        _ => {}
    }
}

fn close(accept: bool) {
    unsafe {
        PostThreadMessageW(GetCurrentThreadId(), CLOSE, usize::from(accept), 0);
    }
}

unsafe extern "system" fn procedure(window: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    if msg == WM_CLOSE {
        close(false);
        return 0;
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    let focus_lost = (msg == WM_TIMER && unsafe { GetForegroundWindow() } != window)
        || (msg == WM_ACTIVATE && wp & 0xffff == 0);
    if focus_lost
        && let Some(in_grace) = STATE.with(|state| {
            let state = state.try_borrow().ok()?;
            let popup = state.popup.as_ref().filter(|popup| popup.window == window)?;
            Some(popup.opened.elapsed() < FOCUS_GRACE)
        })
    {
        if !in_grace {
            close(false);
        } else if msg == WM_TIMER {
            unsafe { focus(window) };
        }
        return 0;
    }
    if msg == WM_PAINT {
        STATE.with(|state| {
            if let Ok(state) = state.try_borrow()
                && let Some(popup) = &state.popup
                && popup.window == window
            {
                paint(popup, &state.rows);
            } else {
                let mut ps = PAINTSTRUCT::default();
                unsafe {
                    BeginPaint(window, &mut ps);
                    EndPaint(window, &ps);
                }
            }
        });
        return 0;
    }
    if matches!(msg, WM_KEYDOWN | WM_CHAR | WM_MOUSEMOVE | WM_LBUTTONUP) {
        STATE.with(|state| {
            if let Ok(mut state) = state.try_borrow_mut() {
                let State { popup, rows } = &mut *state;
                if let Some(popup) = popup.as_mut().filter(|popup| popup.window == window) {
                    match msg {
                        WM_KEYDOWN => on_key(&mut popup.model, rows, wp as u16),
                        WM_CHAR => on_char(popup, wp as u16),
                        _ => {
                            let y = ((lp >> 16) as i16) as i32;
                            let top = (f64::from(FIELD) * popup.scale) as i32;
                            let row = (f64::from(ROW) * popup.scale) as i32;
                            if y >= top {
                                let index = ((y - top) / row) as usize;
                                match &mut popup.model {
                                    Model::Search { query, selection }
                                        if index < hits(rows, query).len() =>
                                    {
                                        *selection = index;
                                        if msg == WM_LBUTTONUP {
                                            close(true);
                                        }
                                    }
                                    Model::Form {
                                        names, selection, ..
                                    } if index < names.len() && msg == WM_LBUTTONUP => {
                                        *selection = index
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    unsafe {
                        InvalidateRect(window, null(), 0);
                    }
                }
            }
        });
        return 0;
    }
    unsafe { DefWindowProcW(window, msg, wp, lp) }
}

fn on_key(model: &mut Model, rows: &[SearchRow], key: u16) {
    if key == VK_ESCAPE {
        close(false);
        return;
    }
    match model {
        Model::Search { query, selection } => {
            let count = hits(rows, query).len();
            match key {
                VK_RETURN if count > 0 => close(true),
                VK_BACK => {
                    *selection = 0;
                    query.pop();
                }
                VK_UP if count > 0 => *selection = (*selection + count - 1) % count,
                VK_DOWN if count > 0 => *selection = (*selection + 1) % count,
                _ => {}
            }
        }
        Model::Form {
            names,
            values,
            selection,
            ..
        } => match key {
            VK_RETURN if *selection + 1 == names.len() => close(true),
            VK_RETURN | VK_TAB | VK_DOWN => *selection = (*selection + 1) % names.len(),
            VK_UP => *selection = (*selection + names.len() - 1) % names.len(),
            VK_BACK => {
                values[*selection].pop();
            }
            _ => {}
        },
    }
}

fn on_char(popup: &mut Popup, unit: u16) {
    if (0xD800..=0xDBFF).contains(&unit) {
        popup.surrogate = Some(unit);
        return;
    }
    let text = if let Some(high) = popup.surrogate.take() {
        String::from_utf16_lossy(&[high, unit])
    } else {
        String::from_utf16_lossy(&[unit])
    };
    match &mut popup.model {
        Model::Search { query, selection } => {
            let remaining = 60_usize.saturating_sub(query.chars().count());
            let input: String = text
                .chars()
                .filter(|c| !c.is_control())
                .take(remaining)
                .collect();
            if !input.is_empty() {
                query.push_str(&input);
                *selection = 0;
            }
        }
        Model::Form {
            values, selection, ..
        } => {
            let input = if unit == 0x16 {
                clipboard_text()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            } else {
                text
            };
            let value = &mut values[*selection];
            let remaining = 500_usize.saturating_sub(value.chars().count());
            value.extend(input.chars().filter(|c| !c.is_control()).take(remaining));
        }
    }
}

pub fn color(red: u32, green: u32, blue: u32) -> u32 {
    red | (green << 8) | (blue << 16)
}

fn paint(popup: &Popup, rows: &[SearchRow]) {
    fn shade(value: u32) -> u32 {
        color(value >> 16, (value >> 8) & 255, value & 255)
    }
    let px = |value: i32| (f64::from(value) * popup.scale) as i32;
    let w = px(WIDTH);
    let h = px(height(&popup.model));
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let front = BeginPaint(popup.window, &mut ps);
        let mem = CreateCompatibleDC(front);
        let bitmap = CreateCompatibleBitmap(front, w, h);
        if mem.is_null() || bitmap.is_null() {
            if !mem.is_null() {
                DeleteDC(mem);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            EndPaint(popup.window, &ps);
            return;
        }
        let old_bitmap = SelectObject(mem, bitmap);
        SetBkMode(mem, TRANSPARENT as i32);
        let fonts = [
            (18, 400, w!("Segoe UI")),
            (15, 700, w!("Consolas")),
            (13, 400, w!("Segoe UI")),
        ]
        .map(|(size, weight, face)| {
            CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face)
        });
        let fill = |left, top, right, bottom, colour| {
            let brush = CreateSolidBrush(shade(colour));
            FillRect(
                mem,
                &RECT {
                    left,
                    top,
                    right,
                    bottom,
                },
                brush,
            );
            DeleteObject(brush);
        };
        let text = |value: &str, font: usize, colour: u32, mut rect: RECT, center: bool| {
            if value.is_empty() {
                return;
            }
            let old = SelectObject(mem, fonts[font]);
            SetTextColor(mem, shade(colour));
            let mut encoded: Vec<_> = value.encode_utf16().chain([0]).collect();
            let flags = DT_SINGLELINE
                | DT_VCENTER
                | DT_END_ELLIPSIS
                | DT_NOPREFIX
                | if center { DT_CENTER } else { 0 };
            DrawTextW(
                mem,
                encoded.as_mut_ptr(),
                (encoded.len() - 1) as i32,
                &mut rect,
                flags,
            );
            if !old.is_null() {
                SelectObject(mem, old);
            }
        };
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        fill(0, 0, w, h, 0x1C1D22);
        fill(0, px(FIELD) - 1, w, px(FIELD), 0x35363D);
        match &popup.model {
            Model::Form {
                title,
                names,
                values,
                selection,
                ..
            } => {
                text(
                    title,
                    0,
                    0xF2F2F2,
                    rect(px(18), 0, w - px(18), px(FIELD)),
                    false,
                );
                for (index, (name, value)) in names.iter().zip(values).enumerate() {
                    let top = px(FIELD + ROW * index as i32);
                    fill(
                        px(150),
                        top + px(6),
                        w - px(14),
                        top + px(ROW - 6),
                        if index == *selection {
                            0x34324A
                        } else {
                            0x26272D
                        },
                    );
                    text(
                        name,
                        2,
                        0xB4A7FF,
                        rect(px(18), top, px(142), top + px(ROW)),
                        false,
                    );
                    let mut shown = if index == *selection {
                        format!("{value}▏")
                    } else {
                        value.clone()
                    };
                    let count = shown.chars().count();
                    if count > 52 {
                        shown = std::iter::once('…')
                            .chain(shown.chars().skip(count - 51))
                            .collect();
                    }
                    text(
                        &shown,
                        2,
                        0xF2F2F2,
                        rect(px(162), top, w - px(24), top + px(ROW)),
                        false,
                    );
                }
                text(
                    "Enter next, then types it     Esc cancels",
                    2,
                    0x8B8C94,
                    rect(0, h - px(FOOT), w, h - px(4)),
                    true,
                );
            }
            Model::Search { query, selection } => {
                let title = if query.is_empty() {
                    "Search snippets…".into()
                } else {
                    format!("{query}▏")
                };
                text(
                    &title,
                    0,
                    if query.is_empty() { 0x9A9BA3 } else { 0xF2F2F2 },
                    rect(px(18), 0, w - px(18), px(FIELD)),
                    false,
                );
                let items = hits(rows, query);
                for (index, item) in items.iter().enumerate() {
                    let top = px(FIELD + ROW * index as i32);
                    if index == *selection {
                        fill(px(6), top + px(3), w - px(6), top + px(ROW - 3), 0x34324A);
                    }
                    fill(px(14), top + px(12), px(18), top + px(ROW - 12), item.color);
                    text(
                        &item.shortcut,
                        1,
                        0xB4A7FF,
                        rect(px(28), top, px(170), top + px(ROW)),
                        false,
                    );
                    text(
                        &item.preview,
                        2,
                        0xE4E4E7,
                        rect(px(178), top, w - px(18), top + px(ROW)),
                        false,
                    );
                }
                if items.is_empty() {
                    text(
                        "No snippets match",
                        2,
                        0x9A9BA3,
                        rect(0, px(FIELD), w, px(FIELD + ROW)),
                        true,
                    );
                }
                text(
                    "↑↓ choose     Enter types it     Esc closes",
                    2,
                    0x8B8C94,
                    rect(0, h - px(FOOT), w, h - px(4)),
                    true,
                );
            }
        }
        BitBlt(front, 0, 0, w, h, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old_bitmap);
        fonts
            .into_iter()
            .filter(|font| !font.is_null())
            .for_each(|font| {
                DeleteObject(font);
            });
        DeleteObject(bitmap);
        DeleteDC(mem);
        EndPaint(popup.window, &ps);
    }
}
