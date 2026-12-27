use super::*;
use std::time::Instant;
use ::windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{
            LibraryLoader::GetModuleHandleW, Power::*, RemoteDesktop::*,
            StationsAndDesktops::*, SystemInformation::*, Threading::*,
        },
        UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Owned, PWSTR, Result as WinResult, w},
};
use futures_channel::{mpsc::UnboundedSender, oneshot};
use raw_window_handle::*;
use std::{
    num::NonZeroIsize,
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, mpsc},
    thread, time::Duration,
};

mod input;
mod media;

const MARK: usize = 0x444f4d4f;
static LAST_KEY: AtomicU32 = AtomicU32::new(0);
static LAST_INPUT: AtomicU32 = AtomicU32::new(0);
static SESSION_LOCK: AtomicBool = AtomicBool::new(false);
static TALK: AtomicU32 = AtomicU32::new(VK_RCONTROL.0 as u32);

pub struct Body {
    glass: Glass,
    input: Arc<Mutex<input::Input>>,
    capture: mpsc::Sender<(Look, oneshot::Sender<Result<Frame, Refused>>)>,
}

fn rect(r: RECT) -> Rect {
    Rect { x: r.left as f64, y: r.top as f64, w: (r.right - r.left) as f64, h: (r.bottom - r.top) as f64 }
}

fn bounds(hwnd: HWND) -> WinResult<Rect> {
    let mut r = RECT::default();
    unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32)
            .or_else(|_| GetWindowRect(hwnd, &mut r))?;
    }
    Ok(rect(r))
}

fn pid(hwnd: HWND) -> u32 {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut id)); }
    id
}

fn ticks(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

fn locked() -> bool {
    unsafe {
        if SESSION_LOCK.load(Relaxed) { return true; }
        let Ok(desk) = OpenInputDesktop(Default::default(), false, DESKTOP_READOBJECTS) else { return true };
        let mut name = [0u16; 64];
        let result = GetUserObjectInformationW(HANDLE(desk.0), UOI_NAME, Some(name.as_mut_ptr().cast()),
            size_of_val(&name) as u32, None);
        let _ = CloseDesktop(desk);
        result.is_err() || !String::from_utf16_lossy(&name).trim_end_matches('\0').eq_ignore_ascii_case("default")
    }
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
    unsafe {
        let mut cloaked = 0u32;
        if IsWindowVisible(hwnd).as_bool() && pid(hwnd) != std::process::id() {
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            if cloaked == 0 { (*(data.0 as *mut Vec<HWND>)).push(hwnd); }
        }
        BOOL(1)
    }
}

impl Body {
    pub async fn start(events: UnboundedSender<BodyEvent>) -> Result<Self, String> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let input = Arc::new(Mutex::new(input::Input::default()));
        let state = input.clone();
        let (tx, rx) = oneshot::channel();
        let notify = events.clone();
        thread::spawn(move || {
            match overlay() {
                Ok((glass, hwnd, keys, mouse)) => {
                    let _ = tx.send(Ok(glass));
                    message_loop(hwnd, state, notify);
                    drop((keys, mouse));
                }
                Err(e) => { let _ = tx.send(Err(format!("Unlock Windows and restart Flamewake. {e}"))); }
            }
        });
        let glass = rx.await.map_err(|_| "Restart Flamewake to reconnect to the desktop.")??;
        let (capture, requests) = mpsc::channel();
        thread::spawn(move || {
            if media::capture(requests).is_err() { let _ = events.unbounded_send(BodyEvent::Lost); }
        });
        Ok(Self { glass, input, capture })
    }

    pub fn screen(&self) -> (Rect, f64) {
        let g = &self.glass;
        (Rect { x: g.x, y: g.y, w: g.w as f64, h: g.h as f64 }, 1.0)
    }

    pub async fn windows(&self) -> Result<Vec<Window>, Refused> {
        unsafe {
            let mut all: Vec<HWND> = vec![];
            EnumWindows(Some(collect), LPARAM((&raw mut all) as _)).map_err(|_| Refused::Unsupported)?;
            let user = GetForegroundWindow();
            let agent = GetAncestor(HWND(self.input.lock().unwrap().keyboard as _), GA_ROOT);
            Ok(all.into_iter().filter_map(|hwnd| {
                let mut title = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
                let n = GetWindowTextW(hwnd, &mut title);
                let mut path = [0u16; 1024];
                let mut len = path.len() as u32;
                let mut born = FILETIME::default();
                let mut app = String::new();
                if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid(hwnd)) {
                    let process = Owned::new(handle);
                    if QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len).is_ok() {
                        let s = String::from_utf16_lossy(&path[..len as usize]);
                        app = std::path::Path::new(&s).file_stem()?.to_string_lossy().into_owned();
                    }
                    let _ = GetProcessTimes(*process, &mut born, &mut FILETIME::default(),
                        &mut FILETIME::default(), &mut FILETIME::default());
                }
                let mut name = String::from_utf16_lossy(&title[..n as usize]);
                // A program with its own frame may have no title and still stand in the taskbar: the head has to see it.
                let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                if name.is_empty() && (style & WS_EX_APPWINDOW.0 != 0
                    || style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0 && GetWindow(hwnd, GW_OWNER).is_err()) {
                    name = "untitled".into();
                }
                Some(Window {
                    id: hwnd.0 as _, app, title: name,
                    rect: bounds(hwnd).ok()?, visible: !IsIconic(hwnd).as_bool(),
                    mine: self.input.lock().unwrap().periods.iter().any(|p| p.contains(&ticks(born))),
                    user: hwnd == user, agent: hwnd == agent,
                })
            }).collect())
        }
    }

    pub async fn look(&self, look: Look) -> Result<Frame, Refused> {
        if locked() { return Err(Refused::Locked); }
        let (tx, rx) = oneshot::channel();
        self.capture.send((look, tx)).map_err(|_| Refused::Unsupported)?;
        rx.await.unwrap_or(Err(Refused::Unsupported))
    }

    pub fn glass(&self) -> Result<Glass, String> {
        Ok(self.glass.clone())
    }

    pub fn talk_key(&self, key: &str) {
        if let Ok(vk) = input::vk(key) { TALK.store(vk.0 as u32, Relaxed); }
    }

    pub fn awake(&self, on: bool) {
        unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }); }
    }

    pub async fn shortcuts(&self) -> String {
        "Meta: Start\nMeta+E: File Explorer\nMeta+R: Run\nMeta+D: Desktop\nMeta+Tab: Task view\nMeta+Left/Right: Snap window\nMeta+Ctrl+Left/Right: Switch desktop\nAlt+Tab: Switch window\nAlt+F4: Close window".into()
    }
}

struct Overlay(NonZeroIsize);

impl HasWindowHandle for Overlay {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        unsafe { Ok(WindowHandle::borrow_raw(Win32WindowHandle::new(self.0).into())) }
    }
}

impl HasDisplayHandle for Overlay {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

impl Pane for Overlay {
    fn show(&self, on: bool) {
        unsafe { let _ = ShowWindowAsync(HWND(self.0.get() as _), if on { SW_SHOWNOACTIVATE } else { SW_HIDE }); }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe { let _ = PostMessageW(Some(HWND(self.0.get() as _)), WM_CLOSE, WPARAM(0), LPARAM(0)); }
    }
}

// HWND and capture exclusion follow cua-driver platform-windows/src/overlay.rs.
fn overlay() -> WinResult<(Glass, HWND, Owned<HHOOK>, Owned<HHOOK>)> {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?.into();
        let class = w!("Flamewake.Glass");
        RegisterClassW(&WNDCLASSW { hInstance: instance, lpszClassName: class, lpfnWndProc: Some(wnd_proc), ..Default::default() });
        let mon = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as _, ..Default::default() };
        GetMonitorInfoW(mon, &mut info).ok()?;
        let r = rect(info.rcMonitor);
        let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED
            | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP, class, None, WS_POPUP,
            r.x as _, r.y as _, r.w as _, r.h as _, None, None, Some(instance), None)?;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)?;
        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION)?;
        SetWinEventHook(EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH, None, Some(desktop), 0, 0, WINEVENT_OUTOFCONTEXT);
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as _, ..Default::default() };
        let _ = GetLastInputInfo(&mut last);
        LAST_INPUT.store(last.dwTime, Relaxed);
        let keys = Owned::new(SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), Some(instance), 0)?);
        let mouse = Owned::new(SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), Some(instance), 0)?);
        let pane = Arc::new(Overlay(NonZeroIsize::new(hwnd.0 as _).unwrap()));
        Ok((Glass { pane, w: r.w as _, h: r.h as _, x: r.x, y: r.y, scale: GetDpiForWindow(hwnd) as f64 / 96.0 }, hwnd, keys, mouse))
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_WTSSESSION_CHANGE => {
                match w.0 as u32 {
                    WTS_SESSION_LOCK => SESSION_LOCK.store(true, Relaxed),
                    WTS_SESSION_UNLOCK => SESSION_LOCK.store(false, Relaxed),
                    _ => return LRESULT(0),
                }
                let _ = PostThreadMessageW(GetCurrentThreadId(), WM_APP, WPARAM(0), LPARAM(0));
            }
            WM_DESTROY => {
                let _ = WTSUnRegisterSessionNotification(hwnd);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        LRESULT(0)
    }
}

unsafe extern "system" fn desktop(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    unsafe { let _ = PostThreadMessageW(GetCurrentThreadId(), WM_APP, WPARAM(0), LPARAM(0)); }
}

unsafe extern "system" fn mouse_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let m = &*(l.0 as *const MSLLHOOKSTRUCT);
            if m.dwExtraInfo != MARK { LAST_INPUT.store(m.time, Relaxed); }
        }
        CallNextHookEx(None, code, w, l)
    }
}

const KEY: u32 = WM_APP + 1;

unsafe extern "system" fn key_hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != MARK {
                LAST_INPUT.store(k.time, Relaxed);
                LAST_KEY.store(k.time, Relaxed);
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let _ = PostThreadMessageW(GetCurrentThreadId(), KEY, WPARAM(k.vkCode as _), LPARAM(down as _));
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

fn message_loop(hwnd: HWND, state: Arc<Mutex<input::Input>>, events: UnboundedSender<BodyEvent>) {
    let emit = |event| { let _ = events.unbounded_send(event); };
    let mut pressed = std::collections::HashSet::new();
    let (mut escape, mut tap, mut start) = (None::<u32>, None::<u32>, None::<u32>);
    let (mut talking, mut latched) = (false, false);
    let mut was_locked = locked();
    if was_locked { emit(BodyEvent::Locked(true)); }
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match msg.message {
                WM_APP if msg.hwnd.is_invalid() => {
                    let now = locked();
                    if now != was_locked {
                        was_locked = now;
                        // A talk key that was latched or held does not survive the lock.
                        if now { (talking, latched, tap, start) = (false, false, None, None) }
                        emit(BodyEvent::Locked(now));
                    }
                }
                WM_TIMER if msg.hwnd == hwnd && msg.wParam.0 == 1 => {
                    let _ = KillTimer(Some(hwnd), 1);
                    if start.is_some() && !latched {
                        talking = true;
                        emit(BodyEvent::Talk(true));
                    }
                }
                KEY if msg.hwnd.is_invalid() => {
                    let vk = msg.wParam.0 as u32;
                    let down = msg.lParam.0 != 0;
                    let now = msg.time;
                    if down {
                        if !pressed.insert(vk) { continue; }
                    } else { pressed.remove(&vk); }
                    if down && vk == VK_ESCAPE.0 as u32 {
                        if escape.take().is_some_and(|t| now.wrapping_sub(t) <= 400) {
                            state.lock().unwrap().release();
                            emit(BodyEvent::Stop);
                        } else { escape = Some(now); }
                    }
                    if vk == TALK.load(Relaxed) && down && pressed.len() == 1 {
                        start = Some(now);
                        SetTimer(Some(hwnd), 1, 150, None);
                    } else if vk == TALK.load(Relaxed) && !down || down {
                        let _ = KillTimer(Some(hwnd), 1);
                        if let Some(t) = start.take() {
                            if talking {
                                talking = false;
                                emit(BodyEvent::Talk(false));
                            } else if !down && now.wrapping_sub(t) <= 150 {
                                if latched || tap.take().is_some_and(|prev| now.wrapping_sub(prev) <= 400) {
                                    latched = !latched;
                                    emit(BodyEvent::Talk(latched));
                                } else { tap = Some(now); }
                            } else { tap = None; }
                        }
                    }
                }
                _ => { DispatchMessageW(&msg); }
            }
        }
    }
}

pub fn needs() -> Vec<(&'static str, bool)> {
    vec![]
}

pub fn fix(_need: &str) -> Result<(), String> {
    Ok(())
}

pub struct Mic {
    stop: usize,
    thread: Option<thread::JoinHandle<()>>,
}
