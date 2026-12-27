use super::*;
use CGEventType as Kind;
use std::collections::HashSet;
use std::sync::OnceLock;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> *const std::ffi::c_void;
    fn AXUIElementCopyAttributeValue(element: *const std::ffi::c_void, attribute: &CFString, value: *mut *const std::ffi::c_void) -> i32;
    fn _AXUIElementGetWindow(element: *const std::ffi::c_void, id: *mut u32) -> i32;
    fn CFRelease(object: *const std::ffi::c_void);
}

/// The window of a program that its keys go to, when the program says.
fn focused(pid: i32) -> Option<WindowId> {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        let mut window = std::ptr::null();
        let found = AXUIElementCopyAttributeValue(app, &CFString::from_str("AXFocusedWindow"), &mut window) == 0;
        CFRelease(app);
        if !found { return None }
        let mut id = 0;
        let known = _AXUIElementGetWindow(window, &mut id) == 0;
        CFRelease(window);
        known.then_some(id as WindowId)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub id: WindowId,
    pid: i32,
    x: f64,
    y: f64,
}

impl Target {
    fn current(self) -> Result<Self, Refused> {
        surfaces().iter().find(|s| s.window.id == self.id && s.pid == self.pid)
            .map(Surface::target).ok_or(Refused::Gone)
    }

    /// Keys are posted to the program, so another window of it with the keyboard would get them.
    fn typing(self) -> Result<Self, Refused> {
        let now = self.current()?;
        if focused(now.pid).is_some_and(|id| id != now.id) { return Err(Refused::Gone) }
        Ok(now)
    }
}

impl Surface {
    fn target(&self) -> Target {
        let w = &self.window;
        Target { id: w.id, pid: self.pid, x: w.rect.x, y: w.rect.y }
    }
}

#[derive(Default)]
pub(super) struct Input {
    pub keyboard: Option<Target>,
    pub last_user: Option<Instant>,
    pub last_input: Option<Instant>,
    pub mine: HashSet<i32>,
    pub locked: bool,
    pointer: Option<Target>,
    x: f64,
    y: f64,
    keys: Vec<(u16, Option<i32>)>,
    primer: Option<Target>,
    buttons: Vec<(Button, Target, i64)>,
    click: Option<(Instant, WindowId, Button, f64, f64, i64)>,
    group: i64,
}

pub(super) fn code(key: &str) -> Option<u16> {
    Some(match key {
        "Enter" => 36, "Tab" => 48, "Space" | " " => 49, "Backspace" => 51, "Escape" => 53,
        "MetaRight" => 54, "Meta" | "MetaLeft" => 55, "Shift" | "ShiftLeft" => 56,
        "CapsLock" => 57, "Alt" | "AltLeft" => 58, "Control" | "ControlLeft" => 59,
        "ShiftRight" => 60, "AltRight" => 61, "ControlRight" => 62, "Fn" => 63,
        "Insert" | "Help" => 114, "Home" => 115, "PageUp" => 116, "Delete" => 117,
        "End" => 119, "PageDown" => 121, "ArrowLeft" => 123, "ArrowRight" => 124,
        "ArrowDown" => 125, "ArrowUp" => 126,
        "F1" => 122, "F2" => 120, "F3" => 99, "F4" => 118, "F5" => 96, "F6" => 97,
        "F7" => 98, "F8" => 100, "F9" => 101, "F10" => 109, "F11" => 103, "F12" => 111,
        "F13" => 105, "F14" => 107, "F15" => 113, "F16" => 106, "F17" => 64,
        "F18" => 79, "F19" => 80, "F20" => 90,
        _ => {
            let k = key.strip_prefix("Key").or_else(|| key.strip_prefix("Digit")).unwrap_or(key);
            if k.len() != 1 { return None }
            b"asdfhgzxcv\0bqwerty123465=97-80]ou[ip\nlj'k;\\,/nm.\t \x60"
                .iter().position(|&c| c == k.as_bytes()[0].to_ascii_lowercase())? as u16
        }
    })
}

pub(super) fn modifier(code: u16) -> u64 {
    match code {
        54 | 55 => 1 << 20, 56 | 60 => 1 << 17, 58 | 61 => 1 << 19,
        59 | 62 => 1 << 18, 63 => 1 << 23, _ => 0,
    }
}

fn send_key(pid: i32, code: u16, down: bool, flags: u64, text: &[u16]) -> Result<(), Refused> {
    let source = CGEventSource::new(CGEventSourceStateID::Private).ok_or(Refused::Unsupported)?;
    let e = CGEvent::new_keyboard_event(Some(&source), code, down).ok_or(Refused::Unsupported)?;
    CGEvent::set_flags(Some(&e), CGEventFlags(flags));
    if !text.is_empty() {
        unsafe { CGEvent::keyboard_set_unicode_string(Some(&e), text.len() as _, text.as_ptr()) }
    }
    if pid == 0 {
        CGEvent::post(CGEventTapLocation::SessionEventTap, Some(&e));
    } else {
        CGEvent::post_to_pid(pid, Some(&e));
    }
    Ok(())
}

type Post = unsafe extern "C" fn(i32, &CGEvent);
type Set = unsafe extern "C" fn(&CGEvent, u32, i64);
type Location = unsafe extern "C" fn(&CGEvent, f64, f64);

// Window routing and Chromium primer from cua-driver/platform-macos input/{mouse,skylight}.rs (MIT).
fn post_mouse(e: &CGEvent, t: Target, local: CGPoint, fields: &[(u32, i64)]) {
    static SPI: OnceLock<(Option<Post>, Option<Set>, Option<Location>)> = OnceLock::new();
    unsafe {
        let (post, set, location) = *SPI.get_or_init(|| {
            libc::dlopen(c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(),
                libc::RTLD_LAZY | libc::RTLD_GLOBAL);
            let symbol = |name: &std::ffi::CStr| libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
            (std::mem::transmute(symbol(c"SLEventPostToPid")),
             std::mem::transmute(symbol(c"SLEventSetIntegerValueField")),
             std::mem::transmute(symbol(c"CGEventSetWindowLocation")))
        });
        let id = t.id as i64;
        for &(field, value) in fields.iter().chain(&[(40, t.pid as i64), (51, id), (91, id), (92, id)]) {
            if let Some(set) = set { set(e, field, value) }
            else { CGEvent::set_integer_value_field(Some(e), CGEventField(field), value) }
        }
        if let Some(location) = location { location(e, local.x, local.y) }
        if let Some(post) = post { post(t.pid, e) } else { CGEvent::post_to_pid(t.pid, Some(e)) }
    }
}

impl Input {
    fn check(&self, pid: i32, front: i32) -> Result<(), Refused> {
        if self.locked || unsafe { IsSecureEventInputEnabled() } != 0 { return Err(Refused::Locked) }
        if pid == front && self.last_user.is_some_and(|at| at.elapsed() < Duration::from_millis(800)) {
            return Err(Refused::UserBusy);
        }
        Ok(())
    }

    fn flags(&self) -> u64 {
        self.keys.iter().fold(0, |flags, (k, _)| flags | modifier(*k))
    }

    fn mouse(&mut self, t: Target, kind: Kind, b: Button, count: i64, phase: i64,
             delta: (f64, f64)) -> Result<(), Refused> {
        let off = phase < 3 && kind != Kind::MouseMoved;
        let point = if off { CGPoint::new(-1., -1.) } else { CGPoint::new(self.x, self.y) };
        let local = if off { point } else { CGPoint::new(self.x - t.x, self.y - t.y) };
        let source = CGEventSource::new(CGEventSourceStateID::Private).ok_or(Refused::Unsupported)?;
        let e = CGEvent::new_mouse_event(Some(&source), kind, point, CGMouseButton(b as u32))
            .ok_or(Refused::Unsupported)?;
        CGEvent::set_flags(Some(&e), CGEventFlags(self.flags()));
        let drag = matches!(kind, Kind::LeftMouseDragged | Kind::RightMouseDragged | Kind::OtherMouseDragged);
        post_mouse(&e, t, local, &[(0, phase), (1, count), (3, b as i64), (4, delta.0.round() as i64),
            (5, delta.1.round() as i64), (7, if drag { 0 } else { 3 }), (58, self.group)]);
        self.last_input = Some(Instant::now());
        Ok(())
    }

    fn button_up(&mut self, button: Button) -> Result<(), Refused> {
        if let Some(i) = self.buttons.iter().position(|v| v.0 == button) {
            let (_, t, count) = self.buttons[i];
            let kind = match button {
                Button::Left => Kind::LeftMouseUp, Button::Right => Kind::RightMouseUp, _ => Kind::OtherMouseUp,
            };
            self.mouse(t, kind, button, count, 3, (0., 0.))?;
            self.buttons.remove(i);
        }
        Ok(())
    }

    fn key_up(&mut self, code: u16) -> Result<(), Refused> {
        if let Some(i) = self.keys.iter().position(|v| v.0 == code) {
            if let Some(pid) = self.keys[i].1 {
                send_key(pid, code, false, self.flags() & !modifier(code), &[])?;
                self.last_input = Some(Instant::now());
            }
            self.keys.remove(i);
        }
        Ok(())
    }

    pub fn release(&mut self) {
        if let Some(t) = self.primer.take() {
            let _ = self.mouse(t, Kind::LeftMouseUp, Button::Left, 1, 2, (0., 0.));
        }
        for (b, _, _) in self.buttons.clone() { let _ = self.button_up(b); }
        for (k, _) in self.keys.clone().into_iter().rev() { let _ = self.key_up(k); }
        self.group += 1;
        self.keyboard = None;
    }
}

impl Body {
    // shortcut: macOS has no public call that moves a window between Spaces, a hidden window stays where it is.
    pub async fn bring(&self, _: WindowId) -> Result<(), Refused> { Ok(()) }

    pub async fn point(&self, window: Option<WindowId>, x: f64, y: f64) -> Result<(), Refused> {
        let all = surfaces();
        let selected = window.map(|id| all.iter().find(|s| s.window.id == id).ok_or(Refused::Gone)).transpose()?;
        let hit = all.iter().find(|s| {
            let r = s.window.rect;
            s.window.visible && selected.is_none_or(|w| w.pid == s.pid && (w.window.id == s.window.id || s.layer > 0))
                && x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
        });
        let front = front();
        let mut input = self.input.lock().unwrap();
        let held = input.buttons.last().copied();
        let target = held.map(|v| v.1).or_else(|| hit.or(selected).map(Surface::target));
        let delta = (x - input.x, y - input.y);
        input.x = x;
        input.y = y;
        input.pointer = target;
        let Some(t) = target else { return Ok(()) };
        input.check(t.pid, front)?;
        let (kind, b) = match held {
            Some((Button::Left, ..)) => (Kind::LeftMouseDragged, Button::Left),
            Some((Button::Right, ..)) => (Kind::RightMouseDragged, Button::Right),
            Some((b, ..)) => (Kind::OtherMouseDragged, b),
            None => (Kind::MouseMoved, Button::Left),
        };
        input.mouse(t, kind, b, 0, 3, delta)
    }

    pub async fn nudge(&self, dx: f64, dy: f64) -> Result<(), Refused> {
        let (t, x, y) = {
            let input = self.input.lock().unwrap();
            (input.pointer.ok_or(Refused::Gone)?, input.x, input.y)
        };
        self.point(Some(t.id), x + dx, y + dy).await
    }

    pub async fn button(&self, button: Button, down: bool) -> Result<(), Refused> {
        if !down { return self.input.lock().unwrap().button_up(button) }
        let pointer = self.input.lock().unwrap().pointer.ok_or(Refused::Gone)?;
        let t = pointer.current()?;
        let id = t.id;
        let front_pid = front();
        let (count, group) = {
            let mut input = self.input.lock().unwrap();
            input.check(t.pid, front_pid)?;
            let count = match input.click {
                Some((at, w, b, x, y, n)) if w == id && b == button && at.elapsed() <= Duration::from_millis(400)
                    && (x - input.x).hypot(y - input.y) <= 4. => n + 1,
                _ => 1,
            };
            if count == 1 {
                input.group += 1;
                input.mouse(t, Kind::MouseMoved, button, 0, 2, (0., 0.))?;
            }
            (count, input.group)
        };
        if count == 1 {
            compio::time::sleep(Duration::from_millis(15)).await;
            if button == Button::Left && t.pid != front_pid {
                {
                    let mut input = self.input.lock().unwrap();
                    if input.group != group { return Err(Refused::Gone) }
                    input.check(t.pid, front_pid)?;
                    input.mouse(t, Kind::LeftMouseDown, button, 1, 1, (0., 0.))?;
                    input.primer = Some(t);
                }
                compio::time::sleep(Duration::from_millis(1)).await;
                {
                    let mut input = self.input.lock().unwrap();
                    if input.group != group { return Err(Refused::Gone) }
                    input.mouse(t, Kind::LeftMouseUp, button, 1, 2, (0., 0.))?;
                    input.primer = None;
                }
                compio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        let front = front();
        let mut input = self.input.lock().unwrap();
        input.check(t.pid, front)?;
        if input.group != group { return Err(Refused::Gone) }
        let kind = match button {
            Button::Left => Kind::LeftMouseDown, Button::Right => Kind::RightMouseDown, _ => Kind::OtherMouseDown,
        };
        input.mouse(t, kind, button, count, 3, (0., 0.))?;
        input.buttons.push((button, t, count));
        input.click = Some((Instant::now(), id, button, input.x, input.y, count));
        input.keyboard = Some(t);
        Ok(())
    }

    pub async fn key(&self, key: &str, down: bool) -> Result<(), Refused> {
        let code = code(key).ok_or(Refused::Unsupported)?;
        if !down { return self.input.lock().unwrap().key_up(code) }
        let (keyboard, flags) = {
            let input = self.input.lock().unwrap();
            (input.keyboard, input.flags() | modifier(code))
        };
        let system = flags & modifier(55) != 0 && (matches!(code, 48 | 49 | 50)
            || flags & modifier(56) != 0 && matches!(code, 20 | 21 | 23)
            || flags & modifier(58) != 0 && code == 53);
        let pid = if system { Some(0) } else { keyboard.map(Target::typing).transpose()?.map(|t| t.pid) };
        let front = front();
        let mut input = self.input.lock().unwrap();
        input.check(pid.unwrap_or(0), front)?;
        if let Some(pid) = pid {
            send_key(pid, code, true, flags, &[])?;
            input.last_input = Some(Instant::now());
        } else if modifier(code) == 0 {
            return Err(Refused::Gone);
        }
        if !input.keys.iter().any(|v| v.0 == code) { input.keys.push((code, pid)); }
        Ok(())
    }

    pub async fn follow_user(&self) -> Result<(), Refused> {
        let pid = front();
        let t = surfaces().iter().find(|s| s.pid == pid && s.window.visible && s.layer == 0)
            .ok_or(Refused::Gone)?.target();
        let mut input = self.input.lock().unwrap();
        input.check(pid, pid)?;
        input.keyboard = Some(t);
        Ok(())
    }

    pub async fn text(&self, text: &str) -> Result<(), Refused> {
        let keyboard = self.input.lock().unwrap().keyboard.ok_or(Refused::Gone)?;
        let pid = keyboard.typing()?.pid;
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.peek() {
            let mut units = Vec::with_capacity(20);
            let code = match c {
                '\t' => { chars.next(); 48 }
                '\r' | '\n' => { chars.next(); 36 }
                _ => {
                    while let Some(c) = chars.next_if(|&c| !matches!(c, '\t' | '\n' | '\r') && units.len() + c.len_utf16() <= 20) {
                        units.extend_from_slice(c.encode_utf16(&mut [0; 2]));
                    }
                    0
                }
            };
            let front = front();
            let mut input = self.input.lock().unwrap();
            input.check(pid, front)?;
            if input.keyboard.is_none() { return Err(Refused::Gone) }
            send_key(pid, code, true, 0, &units)?;
            send_key(pid, code, false, 0, &units)?;
            input.last_input = Some(Instant::now());
        }
        Ok(())
    }

    pub async fn wheel(&self, dx: i32, dy: i32) -> Result<(), Refused> {
        let pointer = self.input.lock().unwrap().pointer.ok_or(Refused::Gone)?;
        let t = pointer.current()?;
        let front = front();
        let mut input = self.input.lock().unwrap();
        input.check(t.pid, front)?;
        let source = CGEventSource::new(CGEventSourceStateID::Private).ok_or(Refused::Unsupported)?;
        let e = CGEvent::new_scroll_wheel_event2(Some(&source), CGScrollEventUnit::Line, 2, -dy, -dx, 0)
            .ok_or(Refused::Unsupported)?;
        CGEvent::set_location(Some(&e), CGPoint::new(input.x, input.y));
        CGEvent::set_flags(Some(&e), CGEventFlags(input.flags()));
        post_mouse(&e, t, CGPoint::new(input.x - t.x, input.y - t.y), &[]);
        input.last_input = Some(Instant::now());
        Ok(())
    }

    pub async fn release(&self) {
        self.input.lock().unwrap().release();
    }
}
