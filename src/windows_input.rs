use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VK_BACK,
    VK_LEFT, VK_RETURN, VK_SHIFT, VK_TAB,
};

pub(crate) const INJECTED_MARKER: usize = 0x46454E58;

fn key(virtual_key: u16, scan: u16, flags: u32) -> INPUT {
    let (scan, extended) = match virtual_key {
        VK_BACK => (0x0E, false),
        VK_TAB => (0x0F, false),
        VK_RETURN => (0x1C, false),
        VK_SHIFT => (0x2A, false),
        VK_LEFT => (0x4B, true),
        0x2E => (0x53, true),
        _ => (scan, false),
    };
    let flags = flags | u32::from(extended);
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: virtual_key,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: INJECTED_MARKER,
            },
        },
    }
}

fn tap(events: &mut Vec<INPUT>, virtual_key: u16, scan: u16, flags: u32) {
    events.push(key(virtual_key, scan, flags));
    events.push(key(virtual_key, scan, flags | KEYEVENTF_KEYUP));
}

fn expansion_input(text: &str) -> Vec<INPUT> {
    let mut events = Vec::new();
    let mut units = text.encode_utf16().peekable();
    while let Some(unit) = units.next() {
        match unit {
            10 | 13 => {
                if unit == 13 && units.peek() == Some(&10) {
                    units.next();
                }
                events.push(key(VK_SHIFT, 0, 0));
                tap(&mut events, VK_RETURN, 0, 0);
                events.push(key(VK_SHIFT, 0, KEYEVENTF_KEYUP));
            }
            9 => tap(&mut events, VK_TAB, 0, 0),
            _ => tap(&mut events, 0, unit, KEYEVENTF_UNICODE),
        }
    }

    events
}

fn text_batches(mut events: &[INPUT]) -> impl Iterator<Item = &[INPUT]> {
    std::iter::from_fn(move || {
        // expansion_input creates only keyboard events and always emits complete taps.
        let first = unsafe { events.first()?.Anonymous.ki };
        let len = if first.wVk == VK_SHIFT
            || first.wVk == 0 && (0xD800..=0xDBFF).contains(&first.wScan)
        {
            4
        } else {
            2
        };
        let (batch, rest) = events.split_at(len);
        events = rest;
        Some(batch)
    })
}

pub(crate) fn virtual_taps(virtual_key: u16, count: usize) -> Vec<INPUT> {
    let mut events = Vec::new();
    for _ in 0..count {
        tap(&mut events, virtual_key, 0, 0);
    }
    events
}

pub(crate) fn send_checked(
    events: &[INPUT],
    target: &crate::windows_target::Target,
    chunk: usize,
    pause: std::time::Duration,
) -> bool {
    send_batches(events.chunks(chunk), target, pause)
}

pub(crate) fn send_text(
    text: &str,
    target: &crate::windows_target::Target,
    pause: std::time::Duration,
) -> bool {
    // Editors can coalesce or reorder distinct VK_PACKET characters in a single burst.
    send_batches(text_batches(&expansion_input(text)), target, pause)
}

fn send_batches<'a>(
    batches: impl Iterator<Item = &'a [INPUT]>,
    target: &crate::windows_target::Target,
    pause: std::time::Duration,
) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SendInput;
    for (index, batch) in batches.enumerate() {
        if index > 0 {
            std::thread::sleep(pause);
        }
        if !target.is_current() {
            return false;
        }
        // The slice contains initialized Win32 INPUT records and remains valid for this call.
        let sent = unsafe {
            SendInput(
                batch.len() as u32,
                batch.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
        if sent != batch.len() as u32 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_unicode_and_shifted_newlines_in_complete_batches() {
        let events = expansion_input("😀\r\n\tab");
        assert_eq!(
            text_batches(&events).map(<[INPUT]>::len).collect::<Vec<_>>(),
            [4, 4, 2, 2, 2]
        );
        let keys: Vec<_> = events
            .iter()
            .map(|input| {
                assert_eq!(input.r#type, INPUT_KEYBOARD);
                // The planner initializes every input with the keyboard variant.
                unsafe { input.Anonymous.ki }
            })
            .collect();
        assert!(
            keys.iter()
                .all(|event| event.dwExtraInfo == INJECTED_MARKER)
        );
        assert_eq!(keys[0].wScan, 0xD83D);
        assert_eq!(keys[2].wScan, 0xDE00);
        assert_eq!(keys[4].wVk, VK_SHIFT);
        assert_eq!(keys[5].wVk, VK_RETURN);
        assert_eq!(keys[7].dwFlags, KEYEVENTF_KEYUP);
        assert_eq!(keys[8].wVk, VK_TAB);
        assert_eq!(keys[10].wScan, u16::from(b'a'));
        assert_eq!(keys[12].wScan, u16::from(b'b'));
    }
}
