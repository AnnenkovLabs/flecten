use super::*;
use ::windows::Win32::{Security::*, System::SystemServices::*};
use Refused::*;

#[derive(Default)]
pub(super) struct Input {
    pub keyboard: u64,
    pub periods: Vec<std::ops::RangeInclusive<u64>>,
    pointer: u64,
    pos: POINT,
    keys: Vec<(VIRTUAL_KEY, u64)>,
    buttons: Vec<Button>,
    click: Option<(u64, Button, POINT, Instant)>,
    drag: Vec<INPUT>,
    chord: bool,
}

pub(super) fn vk(key: &str) -> Result<VIRTUAL_KEY, Refused> {
    Ok(match key {
        "Control" => VK_CONTROL, "ControlLeft" => VK_LCONTROL, "ControlRight" => VK_RCONTROL,
        "Shift" => VK_SHIFT, "ShiftLeft" => VK_LSHIFT, "ShiftRight" => VK_RSHIFT,
        "Alt" => VK_MENU, "AltLeft" => VK_LMENU, "AltRight" | "AltGraph" => VK_RMENU,
        "Meta" | "MetaLeft" => VK_LWIN, "MetaRight" => VK_RWIN,
        "Enter" => VK_RETURN, "Tab" => VK_TAB, "Space" | " " => VK_SPACE,
        "Escape" => VK_ESCAPE, "Backspace" => VK_BACK, "Delete" => VK_DELETE,
        "ArrowLeft" => VK_LEFT, "ArrowRight" => VK_RIGHT, "ArrowUp" => VK_UP, "ArrowDown" => VK_DOWN,
        "Home" => VK_HOME, "End" => VK_END, "PageUp" => VK_PRIOR, "PageDown" => VK_NEXT,
        "Insert" => VK_INSERT, "CapsLock" => VK_CAPITAL, "NumLock" => VK_NUMLOCK,
        "ScrollLock" => VK_SCROLL, "PrintScreen" => VK_SNAPSHOT, "Pause" => VK_PAUSE, "ContextMenu" => VK_APPS,
        _ if key.starts_with('F') && key.len() > 1 => {
            let n = key[1..].parse::<u16>().map_err(|_| Unsupported)?;
            if !(1..=24).contains(&n) { return Err(Unsupported); }
            VIRTUAL_KEY(VK_F1.0 + n - 1)
        }
        _ => {
            let k = key.strip_prefix("Key").or_else(|| key.strip_prefix("Digit")).unwrap_or(key);
            if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() {
                return Ok(VIRTUAL_KEY(k.as_bytes()[0].to_ascii_uppercase() as u16));
            }
            if k.encode_utf16().count() != 1 { return Err(Unsupported); }
            let code = unsafe { VkKeyScanW(k.encode_utf16().next().unwrap()) };
            if code == -1 { return Err(Unsupported); }
            VIRTUAL_KEY(code as u16 & 255)
        }
    })
}

/// Whether the layout types this sign only with Shift or AltGr held: `vk` alone would give its neighbour.
fn shifted(key: &str) -> bool {
    let mut units = key.encode_utf16();
    let (Some(unit), None) = (units.next(), units.next()) else { return false };
    let code = unsafe { VkKeyScanW(unit) };
    !key.as_bytes()[0].is_ascii_alphanumeric() && code != -1 && code >> 8 != 0
}

fn modifier(key: VIRTUAL_KEY) -> bool {
    matches!(key, VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN) || (0xa0..=0xa5).contains(&key.0)
}

// Class routing and child hit testing follow cua-driver platform-windows/src/input/{mouse,keyboard}.rs.
fn synthetic(hwnd: HWND) -> bool {
    let mut buf = [0; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    let class = String::from_utf16_lossy(&buf[..n as usize]);
    class.starts_with("Chrome_WidgetWin_") || class.starts_with("CefBrowser")
        || matches!(class.as_str(), "ApplicationFrameWindow" | "WinUIDesktopWin32WindowClass"
            | "Windows.UI.Core.CoreWindow" | "Microsoft.UI.Content.DesktopChildSiteBridge" | "Chrome_RenderWidgetHostHWND")
}

fn route(hwnd: HWND) -> Result<bool, Refused> {
    if locked() { return Err(Locked); }
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() { return Err(Gone); }
        let id = pid(hwnd);
        let root = GetAncestor(hwnd, GA_ROOT);
        let front = GetForegroundWindow();
        if (id == pid(front) || pid(root) == pid(front)) &&
            (GetTickCount64() as u32).wrapping_sub(LAST_KEY.load(Relaxed)) < 800 { return Err(UserBusy); }
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).map_err(|_| Unsupported)?);
        let mut token = HANDLE::default();
        OpenProcessToken(*process, TOKEN_QUERY, &mut token).map_err(|_| Unsupported)?;
        let token = Owned::new(token);
        let mut elevation = TOKEN_ELEVATION::default();
        GetTokenInformation(*token, TokenElevation, Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as _, &mut 0).map_err(|_| Unsupported)?;
        if elevation.TokenIsElevated != 0 { return Err(Unsupported); }
        let mut current = hwnd;
        while !current.is_invalid() {
            if synthetic(current) { return Ok(true); }
            if current == root { break; }
            current = GetAncestor(current, GA_PARENT);
        }
        Ok(false)
    }
}

fn child(mut hwnd: HWND, point: POINT) -> HWND {
    unsafe {
        loop {
            let mut client = point;
            let _ = ScreenToClient(hwnd, &mut client);
            let next = ChildWindowFromPointEx(hwnd, client, CWP_SKIPINVISIBLE | CWP_SKIPDISABLED | CWP_SKIPTRANSPARENT);
            if next.is_invalid() || next == hwnd { return hwnd; }
            hwnd = next;
        }
    }
}

// Foreground attachment from cua-driver platform-windows/src/input/inject.rs.
fn foreground(target: HWND) -> bool {
    unsafe {
        let old = GetForegroundWindow();
        if old == target { return true; }
        let me = GetCurrentThreadId();
        let tid = GetWindowThreadProcessId(old, None);
        let attached = tid != 0 && tid != me && AttachThreadInput(me, tid, true).as_bool();
        let _ = SetForegroundWindow(target);
        if attached { let _ = AttachThreadInput(me, tid, false); }
        GetForegroundWindow() == target
    }
}

fn scan(hwnd: HWND, key: VIRTUAL_KEY) -> u32 {
    unsafe {
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(hwnd, None));
        MapVirtualKeyExW(key.0 as _, MAPVK_VK_TO_VSC_EX, Some(layout))
    }
}

fn post_key(hwnd: HWND, key: VIRTUAL_KEY, down: bool, alt: bool) -> Result<(), Refused> {
    let code = scan(hwnd, key);
    let bits = 1 | (code & 255) << 16 | ((code >> 8 == 0xe0) as u32) << 24
        | (alt as u32) << 29 | if down { 0 } else { 0xc0000000 };
    let key = match key {
        VK_LCONTROL | VK_RCONTROL => VK_CONTROL, VK_LSHIFT | VK_RSHIFT => VK_SHIFT,
        VK_LMENU | VK_RMENU => VK_MENU, _ => key,
    };
    let msg = if alt || key == VK_MENU { WM_SYSKEYDOWN } else { WM_KEYDOWN };
    unsafe { PostMessageW(Some(hwnd), msg + !down as u32, WPARAM(key.0 as _), LPARAM(bits as _)).map_err(|_| Unsupported) }
}

fn key_event(hwnd: HWND, key: VIRTUAL_KEY, unit: u16, down: bool) -> INPUT {
    let code = scan(hwnd, key);
    let mut flags = if key.0 == 0 { KEYEVENTF_UNICODE } else { KEYBD_EVENT_FLAGS(0) };
    if code >> 8 == 0xe0 { flags |= KEYEVENTF_EXTENDEDKEY; }
    if !down { flags |= KEYEVENTF_KEYUP; }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT {
        wVk: key, wScan: if key.0 == 0 { unit } else { code as u8 as u16 },
        dwFlags: flags, time: 0, dwExtraInfo: MARK,
    } } }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: u32, dx: i32, dy: i32) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT {
        dx, dy, mouseData: data, dwFlags: flags, time: 0, dwExtraInfo: MARK,
    } } }
}

fn motion(p: POINT) -> INPUT {
    unsafe {
        let x = (p.x - GetSystemMetrics(SM_XVIRTUALSCREEN)) as i64;
        let y = (p.y - GetSystemMetrics(SM_YVIRTUALSCREEN)) as i64;
        mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, 0,
            ((x * 65536 + 32768) / GetSystemMetrics(SM_CXVIRTUALSCREEN) as i64) as _,
            ((y * 65536 + 32768) / GetSystemMetrics(SM_CYVIRTUALSCREEN) as i64) as _)
    }
}

fn button_info(b: Button) -> (u32, u32, u16, MOUSE_EVENT_FLAGS) {
    match b {
        Button::Left => (WM_LBUTTONDOWN, MK_LBUTTON.0, 0, MOUSEEVENTF_LEFTDOWN),
        Button::Middle => (WM_MBUTTONDOWN, MK_MBUTTON.0, 0, MOUSEEVENTF_MIDDLEDOWN),
        Button::Right => (WM_RBUTTONDOWN, MK_RBUTTON.0, 0, MOUSEEVENTF_RIGHTDOWN),
        Button::Back => (WM_XBUTTONDOWN, MK_XBUTTON1.0, XBUTTON1, MOUSEEVENTF_XDOWN),
        Button::Forward => (WM_XBUTTONDOWN, MK_XBUTTON2.0, XBUTTON2, MOUSEEVENTF_XDOWN),
    }
}

fn idle(ms: u32) -> Result<(), Refused> {
    let now = unsafe { GetTickCount64() as u32 };
    if now.wrapping_sub(LAST_INPUT.load(Relaxed)) < ms { Err(Unsupported) } else { Ok(()) }
}

impl Input {
    fn note(&mut self) {
        let now = ticks(unsafe { GetSystemTimeAsFileTime() });
        let end = now + 30_000_000;
        if let Some(last) = self.periods.last_mut().filter(|p| p.contains(&now)) {
            *last = *last.start()..=end;
        } else { self.periods.push(now..=end); }
    }

    fn held(&self, keys: &[VIRTUAL_KEY]) -> bool {
        self.keys.iter().any(|(k, _)| keys.contains(k))
    }

    fn send(&mut self, hwnd: HWND, events: &[INPUT], pointer: bool) -> Result<(), Refused> {
        unsafe {
            let desktop = hwnd.is_invalid();
            idle(if desktop { 500 } else { 2000 })?;
            let old = GetForegroundWindow();
            let target = if desktop { old } else { GetAncestor(hwnd, GA_ROOT) };
            let mut cursor = POINT::default();
            if pointer { GetCursorPos(&mut cursor).map_err(|_| Unsupported)?; }
            if !desktop && !foreground(target) { return Err(Unsupported); }
            let mut batch = Vec::new();
            let mods = self.keys.iter().map(|p| p.0).filter(|&k| modifier(k));
            batch.extend(mods.clone().map(|k| key_event(target, k, 0, true)));
            batch.extend_from_slice(events);
            batch.extend(mods.rev().map(|k| key_event(target, k, 0, false)));
            if pointer { batch.push(motion(cursor)); }
            self.note();
            let sent = SendInput(&batch, size_of::<INPUT>() as i32);
            if !desktop && target != old {
                thread::sleep(Duration::from_millis(20));
                // A dialog the input just opened may be in front instead: the user's window comes back all the same.
                if pid(GetForegroundWindow()) == pid(target) { foreground(old); }
            }
            if sent as usize != batch.len() { return Err(Unsupported); }
            Ok(())
        }
    }

    fn post_mouse(&mut self, msg: u32, high: u16) -> Result<(), Refused> {
        let hwnd = HWND(self.pointer as _);
        let mut flags = self.buttons.iter().fold(0, |f, &b| f | button_info(b).1);
        if self.held(&[VK_CONTROL, VK_LCONTROL, VK_RCONTROL]) { flags |= MK_CONTROL.0; }
        if self.held(&[VK_SHIFT, VK_LSHIFT, VK_RSHIFT]) { flags |= MK_SHIFT.0; }
        let mut p = self.pos;
        unsafe {
            if !matches!(msg, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) { let _ = ScreenToClient(hwnd, &mut p); }
            let xy = (p.x as u16 as usize) | (p.y as u16 as usize) << 16;
            self.note();
            PostMessageW(Some(hwnd), msg, WPARAM(flags as usize | (high as usize) << 16), LPARAM(xy as _))
                .map_err(|_| Unsupported)
        }
    }

    pub(super) fn release(&mut self) {
        while let Some((key, id)) = self.keys.pop() {
            if id != 0 { let _ = post_key(HWND(id as _), key, false, self.held(&[VK_MENU])); }
        }
        while let Some(b) = self.buttons.pop() {
            let (msg, _, x, _) = button_info(b);
            if self.drag.is_empty() { let _ = self.post_mouse(msg + 1, x); }
        }
        self.drag.clear();
        self.keyboard = 0;
        self.chord = false;
    }
}

impl Body {
    /// Puts a minimized window back on the screen without giving it the user's focus. `Refused::Moved` when it had to.
    pub async fn bring(&self, window: WindowId) -> Result<(), Refused> {
        let hwnd = HWND(window as _);
        if unsafe { !IsIconic(hwnd).as_bool() } { return Ok(()); }
        let _ = unsafe { ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE) };
        Err(Refused::Moved)
    }

    pub async fn point(&self, window: Option<WindowId>, x: f64, y: f64) -> Result<(), Refused> {
        let mut s = self.input.lock().unwrap();
        let p = POINT { x: x.round() as _, y: y.round() as _ };
        let hwnd = if s.buttons.is_empty() {
            let root = window.map(|id| HWND(id as _)).unwrap_or_else(|| unsafe { WindowFromPoint(p) });
            child(root, p)
        } else { HWND(s.pointer as _) };
        let synth = route(hwnd)?;
        s.pointer = hwnd.0 as _;
        s.pos = p;
        if !s.drag.is_empty() { s.drag.push(motion(p)); return Ok(()); }
        if synth { s.send(hwnd, &[motion(p)], true) } else { s.post_mouse(WM_MOUSEMOVE, 0) }
    }

    pub async fn nudge(&self, dx: f64, dy: f64) -> Result<(), Refused> {
        let mut s = self.input.lock().unwrap();
        let hwnd = HWND(s.pointer as _);
        route(hwnd)?;
        let (dx, dy) = (dx.round() as i32, dy.round() as i32);
        let event = mouse(MOUSEEVENTF_MOVE, 0, dx, dy);
        if s.drag.is_empty() { s.send(hwnd, &[event], true)?; } else { s.drag.push(event); }
        s.pos.x += dx;
        s.pos.y += dy;
        Ok(())
    }

    pub async fn button(&self, button: Button, down: bool) -> Result<(), Refused> {
        let mut s = self.input.lock().unwrap();
        let hwnd = HWND(s.pointer as _);
        let synth = route(hwnd)?;
        let (msg, _, x, flags) = button_info(button);
        let p = s.pos;
        if down {
            if synth { idle(2000)?; }
            s.buttons.push(button);
        } else { s.buttons.retain(|b| *b != button); }
        if synth {
            // Send a complete gesture so no physical button stays down while the user resumes work.
            if s.drag.is_empty() { s.drag.push(motion(p)); }
            let flag = if down { flags } else { MOUSE_EVENT_FLAGS(flags.0 << 1) };
            s.drag.push(mouse(flag, x as _, 0, 0));
            if s.buttons.is_empty() {
                let drag = std::mem::take(&mut s.drag);
                s.send(hwnd, &drag, true)?;
            }
        } else {
            let double = down && s.click.take().is_some_and(|(id, b, prev, time)| unsafe {
                id == s.pointer && b == button && time.elapsed().as_millis() <= GetDoubleClickTime() as u128
                    && (p.x - prev.x).abs() <= GetSystemMetrics(SM_CXDOUBLECLK) / 2
                    && (p.y - prev.y).abs() <= GetSystemMetrics(SM_CYDOUBLECLK) / 2
                    && GetClassLongPtrW(hwnd, GCL_STYLE) as u32 & CS_DBLCLKS.0 != 0
            });
            if down && !double { s.click = Some((s.pointer, button, p, Instant::now())); }
            s.post_mouse(msg + if double { 2 } else { !down as u32 }, x)?;
        }
        if down { s.keyboard = s.pointer; }
        Ok(())
    }

    pub async fn wheel(&self, dx: i32, dy: i32) -> Result<(), Refused> {
        let mut s = self.input.lock().unwrap();
        let hwnd = HWND(s.pointer as _);
        let synth = route(hwnd)?;
        let mut batch = vec![motion(s.pos)];
        for (n, msg, flags) in [(dx, WM_MOUSEHWHEEL, MOUSEEVENTF_HWHEEL), (-dy, WM_MOUSEWHEEL, MOUSEEVENTF_WHEEL)] {
            if n == 0 { continue; }
            let delta = n * WHEEL_DELTA as i32;
            if synth { batch.push(mouse(flags, delta as _, 0, 0)); } else { s.post_mouse(msg, delta as _)?; }
        }
        if synth { s.send(hwnd, &batch, true)?; }
        Ok(())
    }

    pub async fn key(&self, key: &str, down: bool) -> Result<(), Refused> {
        // Such a sign pressed alone is typed as text. With a modifier held it is a shortcut, and the bare key is right.
        if shifted(key) && !self.input.lock().unwrap().keys.iter().any(|(k, _)| modifier(*k)) {
            return if down { self.text(key).await } else { Ok(()) };
        }
        let key = vk(key)?;
        let mut s = self.input.lock().unwrap();
        if locked() { return Err(Locked); }
        let meta = matches!(key, VK_LWIN | VK_RWIN);
        let desktop = s.held(&[VK_LWIN, VK_RWIN]);
        let alt = s.held(&[VK_MENU, VK_LMENU, VK_RMENU]);
        if !down {
            if let Some(i) = s.keys.iter().position(|p| p.0 == key) {
                if meta && !s.chord { s.send(HWND::default(), &[], false)?; }
                let (_, id) = s.keys[i];
                if id != 0 { post_key(HWND(id as _), key, false, alt)?; }
                s.keys.remove(i);
            }
            return Ok(());
        }
        let hwnd = HWND(s.keyboard as _);
        let mut recipient = 0;
        if meta { s.chord = false; }
        else if desktop {
            if !modifier(key) {
                s.chord = true;
                s.send(HWND::default(), &[key_event(hwnd, key, 0, true), key_event(hwnd, key, 0, false)], false)?;
            }
        } else if !hwnd.is_invalid() || !modifier(key) {
            // A classic window reads Ctrl, Shift and Alt from the keyboard state, which posted messages leave alone.
            if route(hwnd)? || !modifier(key) && s.keys.iter().any(|(k, _)| modifier(*k)) {
                if !modifier(key) {
                    s.send(hwnd, &[key_event(hwnd, key, 0, true), key_event(hwnd, key, 0, false)], false)?;
                }
            } else {
                s.note();
                post_key(hwnd, key, true, alt)?;
                recipient = s.keyboard;
            }
        }
        if !s.held(&[key]) { s.keys.push((key, recipient)); }
        Ok(())
    }

    pub async fn follow_user(&self) -> Result<(), Refused> {
        unsafe {
            let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as _, ..Default::default() };
            GetGUIThreadInfo(0, &mut info).map_err(|_| Gone)?;
            route(info.hwndFocus)?;
            self.input.lock().unwrap().keyboard = info.hwndFocus.0 as _;
        }
        Ok(())
    }

    pub async fn text(&self, text: &str) -> Result<(), Refused> {
        let mut s = self.input.lock().unwrap();
        let hwnd = HWND(s.keyboard as _);
        let synth = route(hwnd)?;
        let mut batch = Vec::new();
        if !synth { s.note(); }
        for unit in text.encode_utf16() {
            let key = match unit { 10 | 13 => VK_RETURN, 9 => VK_TAB, _ => VIRTUAL_KEY(0) };
            if synth {
                batch.push(key_event(hwnd, key, unit, true));
                batch.push(key_event(hwnd, key, unit, false));
            } else if key.0 != 0 {
                post_key(hwnd, key, true, false)?;
                post_key(hwnd, key, false, false)?;
                thread::sleep(Duration::from_millis(10));
            } else {
                unsafe { PostMessageW(Some(hwnd), WM_CHAR, WPARAM(unit as _), LPARAM(1)).map_err(|_| Unsupported)?; }
            }
        }
        if synth { s.send(hwnd, &batch, false)?; }
        Ok(())
    }

    pub async fn release(&self) {
        self.input.lock().unwrap().release();
    }
}
