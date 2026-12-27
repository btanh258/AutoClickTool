use crate::model::{Action, Button, Playback, Recording};
use smol_str::{SmolStr, format_smolstr};
use std::{
    cell::RefCell,
    io,
    mem::size_of,
    ptr::null_mut,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub enum HookMode {
    Record { moves: bool, scroll: bool },
    Play(mpsc::Sender<()>),
}

struct Capture {
    mode: HookMode,
    started: Instant,
    last_move: Option<(i32, i32, f64)>,
    actions: Recording,
}

thread_local! { static CAPTURE: RefCell<Option<Capture>> = const { RefCell::new(None) }; }

pub struct Hook(u32);

impl Hook {
    pub fn start(
        mode: HookMode,
        done: impl FnOnce(Recording) + Send + 'static,
    ) -> io::Result<Self> {
        let (ready_tx, ready_rx) = mpsc::sync_channel(0);
        thread::spawn(move || unsafe {
            // Creating the queue first guarantees the owner can post WM_QUIT.
            let mut message = MSG::default();
            PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
            CAPTURE.with(|state| {
                state.replace(Some(Capture {
                    mode,
                    started: Instant::now(),
                    last_move: None,
                    actions: Recording::default(),
                }))
            });
            let module = GetModuleHandleW(std::ptr::null());
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0);
            let record = CAPTURE.with_borrow(|state| {
                matches!(state.as_ref().unwrap().mode, HookMode::Record { .. })
            });
            let keyboard_error = keyboard.is_null().then(io::Error::last_os_error);
            let mouse = if record {
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0)
            } else {
                null_mut()
            };
            let ready = if let Some(error) = keyboard_error {
                Err(error)
            } else if record && mouse.is_null() {
                Err(io::Error::last_os_error())
            } else {
                Ok(GetCurrentThreadId())
            };
            let installed = ready.is_ok();
            if ready_tx.send(ready).is_ok() && installed {
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if !mouse.is_null() {
                UnhookWindowsHookEx(mouse);
            }
            if !keyboard.is_null() {
                UnhookWindowsHookEx(keyboard);
            }
            if installed {
                done(CAPTURE.with(|state| state.take().unwrap().actions));
            }
        });
        ready_rx.recv().map_err(io::Error::other)?.map(Self)
    }

    pub fn stop(&self) {
        unsafe {
            PostThreadMessageW(self.0, WM_QUIT, 0, 0);
        }
    }
}

const INJECTED_BY_MACRO: usize = 0x4155_544F;

unsafe extern "system" fn keyboard_hook(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // The Windows hook owns the struct for the duration of this callback.
        let key = unsafe { &*(data as *const KBDLLHOOKSTRUCT) };
        let press = matches!(message as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let release = matches!(message as u32, WM_KEYUP | WM_SYSKEYUP);
        let block = CAPTURE.with_borrow_mut(|state| {
            let Some(state) = state else {
                return false;
            };
            match &state.mode {
                HookMode::Record { .. } if key.vkCode == u32::from(VK_F12) => {
                    if press {
                        unsafe { PostQuitMessage(0) };
                    }
                    true
                }
                HookMode::Record { .. } if press || release => {
                    let id = format_smolstr!(
                        "vk:{}:{}",
                        key.vkCode,
                        u8::from(key.flags & LLKHF_EXTENDED != 0)
                    );
                    let time = state.started.elapsed().as_secs_f64();
                    state.actions.push(if press {
                        Action::KeyPress(id, time)
                    } else {
                        Action::KeyRelease(id, time)
                    });
                    false
                }
                HookMode::Play(cancel)
                    if key.vkCode == u32::from(VK_F11) && key.dwExtraInfo != INJECTED_BY_MACRO =>
                {
                    if press {
                        let _ = cancel.send(());
                    }
                    true
                }
                _ => false,
            }
        });
        if block {
            return 1;
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}

unsafe extern "system" fn mouse_hook(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(data as *const MSLLHOOKSTRUCT) };
        CAPTURE.with_borrow_mut(|state| {
            let Some(state) = state else {
                return;
            };
            let HookMode::Record { moves, scroll } = state.mode else {
                return;
            };
            if message as u32 == WM_MOUSEMOVE && !moves {
                return;
            }
            let (x, y) = (event.pt.x, event.pt.y);
            let time = state.started.elapsed().as_secs_f64();
            let high_word = (event.mouseData >> 16) as i16;
            let button = match message as u32 {
                WM_LBUTTONDOWN | WM_LBUTTONUP => Button::Left,
                WM_RBUTTONDOWN | WM_RBUTTONUP => Button::Right,
                WM_MBUTTONDOWN | WM_MBUTTONUP => Button::Middle,
                WM_XBUTTONDOWN | WM_XBUTTONUP => {
                    if high_word == 1 {
                        Button::X1
                    } else {
                        Button::X2
                    }
                }
                WM_MOUSEMOVE => {
                    if state.last_move.is_some_and(|(px, py, pt)| {
                        x.abs_diff(px) < 8 && y.abs_diff(py) < 8 && time - pt < 0.05
                    }) {
                        return;
                    }
                    state.last_move = Some((x, y, time));
                    state.actions.push(Action::MouseMove((x, y), time));
                    return;
                }
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL if scroll => {
                    // Legacy files use detents. Fractional Windows wheel deltas stay exact.
                    let step = i32::from(high_word);
                    let (dx, dy) = if message as u32 == WM_MOUSEWHEEL {
                        (0, step)
                    } else {
                        (step, 0)
                    };
                    state.actions.push(if step % 120 == 0 {
                        Action::MouseScroll((x, y, dx / 120, dy / 120), time)
                    } else {
                        Action::MouseWheel((x, y, dx, dy), time)
                    });
                    return;
                }
                _ => return,
            };
            let position = (x, y, button);
            let down = matches!(
                message as u32,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
            );
            state.actions.push(if down {
                Action::MouseDown(position, time)
            } else {
                Action::MouseUp(position, time)
            });
        });
    }
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}

#[derive(Clone, Debug, PartialEq)]
enum Key {
    Virtual(u16, bool),
    Unicode(Vec<u16>),
}

fn parse_key(text: &str, shortcut: bool) -> Option<Key> {
    if let Some(text) = text.strip_prefix("vk:") {
        let (code, extended) = text.split_once(':')?;
        let code: u16 = code.parse().ok()?;
        return (1..=254)
            .contains(&code)
            .then_some(Key::Virtual(code, extended == "1"));
    }
    if let Some(text) = text
        .strip_prefix('<')
        .and_then(|value| value.strip_suffix('>'))
    {
        let code: u16 = text.parse().ok()?;
        return Some(Key::Virtual(code, false));
    }
    if let Some(name) = text.strip_prefix("Key.") {
        if let Some(number) = name
            .strip_prefix('f')
            .and_then(|number| number.parse::<u16>().ok())
        {
            return (1..=24)
                .contains(&number)
                .then(|| Key::Virtual(VK_F1 + number - 1, false));
        }
        let (key, extended) = match name {
            "alt" | "alt_l" => (VK_LMENU, false),
            "alt_gr" | "alt_r" => (VK_RMENU, true),
            "ctrl" | "ctrl_l" => (VK_LCONTROL, false),
            "ctrl_r" => (VK_RCONTROL, true),
            "shift" | "shift_l" => (VK_LSHIFT, false),
            "shift_r" => (VK_RSHIFT, false),
            "cmd" | "cmd_l" => (VK_LWIN, true),
            "cmd_r" => (VK_RWIN, true),
            "enter" => (VK_RETURN, false),
            "space" => (VK_SPACE, false),
            "tab" => (VK_TAB, false),
            "backspace" => (VK_BACK, false),
            "esc" => (VK_ESCAPE, false),
            "up" => (VK_UP, true),
            "down" => (VK_DOWN, true),
            "left" => (VK_LEFT, true),
            "right" => (VK_RIGHT, true),
            "home" => (VK_HOME, true),
            "end" => (VK_END, true),
            "page_up" => (VK_PRIOR, true),
            "page_down" => (VK_NEXT, true),
            "delete" => (VK_DELETE, true),
            "insert" => (VK_INSERT, true),
            "caps_lock" => (VK_CAPITAL, false),
            "num_lock" => (VK_NUMLOCK, true),
            "scroll_lock" => (VK_SCROLL, false),
            "pause" => (VK_PAUSE, false),
            "print_screen" => (VK_SNAPSHOT, true),
            "menu" => (VK_APPS, true),
            "media_play_pause" => (VK_MEDIA_PLAY_PAUSE, true),
            "media_volume_mute" => (VK_VOLUME_MUTE, true),
            "media_volume_down" => (VK_VOLUME_DOWN, true),
            "media_volume_up" => (VK_VOLUME_UP, true),
            "media_previous" => (VK_MEDIA_PREV_TRACK, true),
            "media_next" => (VK_MEDIA_NEXT_TRACK, true),
            _ => return None,
        };
        return Some(Key::Virtual(key, extended));
    }
    let text = if text.chars().count() == 1 {
        text
    } else {
        text.rsplit_once('+')?.1
    };
    let units: Vec<_> = text.encode_utf16().collect();
    if units.len() == 1 && shortcut {
        let key = unsafe { VkKeyScanW(units[0]) };
        if key != -1 {
            return Some(Key::Virtual(key as u16 & 0xff, false));
        }
    }
    (!units.is_empty()).then_some(Key::Unicode(units))
}

#[derive(PartialEq)]
enum Held {
    Key(SmolStr, Key),
    Mouse(Button),
}

impl Held {
    fn send(&self, down: bool) -> io::Result<()> {
        match self {
            Self::Key(_, Key::Virtual(key, extended)) => {
                let flags = if *extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
                send(&[keyboard_input(*key, 0, flags, down)])
            }
            Self::Key(_, Key::Unicode(units)) => {
                let inputs: Vec<_> = units
                    .iter()
                    .map(|&unit| keyboard_input(0, unit, KEYEVENTF_UNICODE, down))
                    .collect();
                send(&inputs)
            }
            Self::Mouse(button) => {
                let (press, release, data) = match button {
                    Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
                    Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
                    Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
                    Button::X1 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
                    Button::X2 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
                };
                send(&[mouse_input(0, 0, if down { press } else { release }, data)])
            }
        }
    }
}

fn keyboard_input(vk: u16, scan: u16, flags: u32, down: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags | if down { 0 } else { KEYEVENTF_KEYUP },
                dwExtraInfo: INJECTED_BY_MACRO,
                time: 0,
            },
        },
    }
}

fn mouse_input(x: i32, y: i32, flags: u32, data: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: x,
                dy: y,
                mouseData: data,
                dwFlags: flags,
                dwExtraInfo: INJECTED_BY_MACRO,
                time: 0,
            },
        },
    }
}

fn send(items: &[INPUT]) -> io::Result<()> {
    if unsafe {
        SendInput(
            items.len() as u32,
            items.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    } == items.len() as u32
    {
        Ok(())
    } else {
        Err(io::Error::other(
            "Windows từ chối phát thao tác. Hãy kiểm tra quyền của cửa sổ đích.",
        ))
    }
}

struct Screen {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}
impl Screen {
    fn current() -> Self {
        unsafe {
            Self {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        }
    }

    fn move_to(&self, x: i32, y: i32) -> io::Result<()> {
        let normalize = |value: i32, origin: i32, size: i32| {
            let offset = (i64::from(value) - i64::from(origin)).clamp(0, i64::from(size) - 1);
            ((offset * 65_536 + 32_768) / i64::from(size)) as i32
        };
        if self.width < 1 || self.height < 1 {
            return Err(io::Error::other("Không xác định được tọa độ màn hình."));
        }
        send(&[mouse_input(
            normalize(x, self.x, self.width),
            normalize(y, self.y, self.height),
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            0,
        )])
    }
}

fn emit(action: &Action, screen: &Screen, held: &mut Vec<Held>) -> io::Result<()> {
    let (input, down) = match action {
        Action::MouseMove((x, y), _) => return screen.move_to(*x, *y),
        Action::MouseScroll((x, y, dx, dy), _) | Action::MouseWheel((x, y, dx, dy), _) => {
            screen.move_to(*x, *y)?;
            let multiplier = if matches!(action, Action::MouseScroll(..)) {
                120
            } else {
                1
            };
            for (steps, flags) in [(*dx, MOUSEEVENTF_HWHEEL), (*dy, MOUSEEVENTF_WHEEL)] {
                if steps != 0 {
                    send(&[mouse_input(
                        0,
                        0,
                        flags,
                        steps.saturating_mul(multiplier) as u32,
                    )])?;
                }
            }
            return Ok(());
        }
        Action::MouseDown((x, y, button), _) | Action::MouseUp((x, y, button), _) => {
            screen.move_to(*x, *y)?;
            (
                Held::Mouse(*button),
                matches!(action, Action::MouseDown(..)),
            )
        }
        Action::KeyPress(text, _) | Action::KeyRelease(text, _) => {
            let shortcut = held.iter().any(|item| {
                matches!(
                    item,
                    Held::Key(
                        _,
                        Key::Virtual(
                            VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN,
                            _
                        )
                    )
                )
            });
            let key = held
                .iter()
                .find_map(|item| match item {
                    Held::Key(name, key) if name == text => Some(key.clone()),
                    _ => None,
                })
                .or_else(|| parse_key(text, shortcut))
                .ok_or_else(|| io::Error::other(format!("Phím không hỗ trợ: {text}")))?;
            (
                Held::Key(text.clone(), key),
                matches!(action, Action::KeyPress(..)),
            )
        }
    };
    let position = held.iter().position(|item| item == &input);
    if down && position.is_none() {
        held.push(input);
        held.last().unwrap().send(true)?;
    } else {
        input.send(down)?;
        if !down && let Some(index) = position {
            held.remove(index);
        }
    }
    Ok(())
}

pub fn play(
    events: Arc<Recording>,
    settings: Playback,
    stop: mpsc::Receiver<()>,
    status: impl FnMut(u64),
) -> io::Result<()> {
    let mut held = Vec::new();
    let result = play_inner(&events, settings, &stop, status, &mut held);
    let mut result = result;
    for input in held.iter().rev() {
        if let Err(error) = input.send(false) {
            result = result.and(Err(error));
        }
    }
    result
}

fn play_inner(
    events: &Recording,
    settings: Playback,
    stop: &mpsc::Receiver<()>,
    mut status: impl FnMut(u64),
    held: &mut Vec<Held>,
) -> io::Result<()> {
    let wait = |mut duration: Duration| {
        // Events with equal timestamps and zero-delay loops still have to
        // honor cancellation, but don't need to set up a timed wait.
        if duration.is_zero() {
            return matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty));
        }
        loop {
            let chunk = duration.min(Duration::from_secs(3600));
            if !matches!(
                stop.recv_timeout(chunk),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                return false;
            }
            duration -= chunk;
            if duration.is_zero() {
                return true;
            }
        }
    };
    if !wait(settings.pre_delay) {
        return Ok(());
    }
    let screen = Screen::current();
    let mut round = 0_u64;
    while settings.loops == 0 || round < settings.loops {
        round = round.saturating_add(1);
        status(round);
        let started = Instant::now();
        for event in events.iter() {
            let elapsed = Duration::try_from_secs_f64(event.time() / settings.speed)
                .map_err(|_| io::Error::other("Thời gian phát vượt quá giới hạn."))?;
            if !wait(elapsed.saturating_sub(started.elapsed())) {
                return Ok(());
            }
            emit(event, &screen, held)?;
        }
        for input in held.iter().rev() {
            input.send(false)?;
        }
        held.clear();
        if settings.loops == round || !wait(settings.delay) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_shortcuts_and_plus_parse() {
        assert_eq!(
            parse_key("Key.ctrl_l", false),
            Some(Key::Virtual(VK_LCONTROL, false))
        );
        assert_eq!(parse_key("ctrl+c", false), Some(Key::Unicode(vec![99])));
        assert_eq!(parse_key("+", false), Some(Key::Unicode(vec![43])));
        assert_eq!(parse_key("Key.f65535", false), None);
        assert_eq!(
            parse_key("vk:165:1", false),
            Some(Key::Virtual(VK_RMENU, true))
        );
    }

    #[test]
    fn cancellation_interrupts_pre_delay() {
        let (tx, rx) = mpsc::channel();
        tx.send(()).unwrap();
        let playback = Playback {
            loops: 0,
            delay: Duration::ZERO,
            pre_delay: Duration::from_secs(60),
            speed: 1.0,
        };
        play(Arc::new(Recording::default()), playback, rx, |_| {
            panic!("playback started after cancellation")
        })
        .unwrap();
    }

    #[test]
    fn zero_delay_playback_stops_when_the_sender_is_gone() {
        let (tx, rx) = mpsc::channel();
        drop(tx);
        let playback = Playback {
            loops: 1,
            delay: Duration::ZERO,
            pre_delay: Duration::ZERO,
            speed: 1.0,
        };
        play(Arc::new(Recording::default()), playback, rx, |_| {
            panic!("playback started after disconnection")
        })
        .unwrap();
    }
}
