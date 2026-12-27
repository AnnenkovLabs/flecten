use super::*;
use input::{Input, code, modifier};
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2_core_foundation::{CFDictionary, CFMachPort, CFNotificationCenter, CFNotificationSuspensionBehavior,
    CFRetained, CFRunLoop, kCFRunLoopCommonModes};
use objc2_foundation::NSNotification;
use std::collections::HashSet;
use std::ffi::c_void;

const DOUBLE: Duration = Duration::from_millis(400);
const HOLD: Duration = Duration::from_millis(150);

#[derive(Default)]
struct Keys {
    talk: Option<u16>,
    pressed: HashSet<u16>,
    escape: Option<Instant>,
    start: Option<Instant>,
    short: Option<Instant>,
    held: bool,
    latched: bool,
}

struct Tap {
    input: Arc<Mutex<Input>>,
    events: UnboundedSender<BodyEvent>,
    keys: Arc<Mutex<Keys>>,
    port: Option<CFRetained<CFMachPort>>,
    observers: Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

impl Body {
    pub fn talk_key(&self, key: &str) {
        let tap = self.tap;
        let talk = code(key);
        DispatchQueue::main().exec_async(move || unsafe {
            let tap = &*(tap as *const Tap);
            *tap.keys.lock().unwrap() = Keys { talk, ..Keys::default() };
        });
    }
}

unsafe extern "C-unwind" fn key_event(_: CGEventTapProxy, kind: CGEventType, event: NonNull<CGEvent>,
                                      data: *mut c_void) -> *mut CGEvent {
    let tap = unsafe { &*data.cast::<Tap>() };
    if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
        CGEvent::tap_enable(tap.port.as_ref().unwrap(), true);
        return event.as_ptr();
    }
    let e = Some(unsafe { event.as_ref() });
    let field = |f| CGEvent::integer_value_field(e, f);
    if field(CGEventField::EventSourceStateID) as i32 == CGEventSourceStateID::Private.0
        && field(CGEventField::EventSourceUnixProcessID) == std::process::id() as i64 {
        return event.as_ptr();
    }
    let now = Instant::now();
    tap.input.lock().unwrap().last_user = Some(now);
    if field(CGEventField::KeyboardEventAutorepeat) != 0 { return event.as_ptr() }
    let key = field(CGEventField::KeyboardEventKeycode) as u16;
    let mut keys = tap.keys.lock().unwrap();
    let flags = CGEvent::flags(e).0;
    let down = kind == CGEventType::KeyDown || kind == CGEventType::FlagsChanged
        && !keys.pressed.contains(&key) && flags & modifier(key) != 0;
    if down { keys.pressed.insert(key); } else { keys.pressed.remove(&key); }
    if down && key == 53 {
        if keys.escape.replace(now).is_some_and(|at| now - at <= DOUBLE) {
            keys.escape = None;
            tap.input.lock().unwrap().release();
            let _ = tap.events.unbounded_send(BodyEvent::Stop);
        }
    }
    if keys.talk != Some(key) {
        if down {
            keys.start = None;
            keys.short = None;
            if std::mem::take(&mut keys.held) {
                let _ = tap.events.unbounded_send(BodyEvent::Talk(false));
            }
        }
    } else if down {
        if keys.pressed.len() == 1 && flags & 0x1e0000 & !modifier(key) == 0 {
            keys.start = Some(now);
            let state = Arc::downgrade(&tap.keys);
            let events = tap.events.clone();
            let _ = DispatchQueue::main().after(HOLD.try_into().unwrap(), move || {
                let Some(state) = state.upgrade() else { return };
                let mut keys = state.lock().unwrap();
                if keys.start == Some(now) && !keys.latched {
                    keys.held = true;
                    keys.short = None;
                    let _ = events.unbounded_send(BodyEvent::Talk(true));
                }
            });
        }
    } else if let Some(start) = keys.start.take() {
        if std::mem::take(&mut keys.held) {
            let _ = tap.events.unbounded_send(BodyEvent::Talk(false));
        } else if now - start <= HOLD {
            if keys.latched || keys.short.is_some_and(|at| start - at <= DOUBLE) {
                keys.short = None;
                keys.latched = !keys.latched;
                let _ = tap.events.unbounded_send(BodyEvent::Talk(keys.latched));
            } else {
                keys.short = Some(start);
            }
        }
    }
    event.as_ptr()
}

unsafe extern "C-unwind" fn lock_event(_: *mut CFNotificationCenter, data: *mut c_void, name: *const CFString,
                                       _: *const c_void, _: *const CFDictionary) {
    let tap = unsafe { &*data.cast::<Tap>() };
    let locked = unsafe { &*name }.to_string() == "com.apple.screenIsLocked";
    if locked {
        // A talk key that was latched or held does not survive the lock.
        let mut keys = tap.keys.lock().unwrap();
        *keys = Keys { talk: keys.talk, ..Keys::default() };
    }
    let mut input = tap.input.lock().unwrap();
    input.locked = locked;
    if locked { input.release() }
    let _ = tap.events.unbounded_send(BodyEvent::Locked(locked));
}

pub(super) fn install(events: UnboundedSender<BodyEvent>, input: Arc<Mutex<Input>>) -> Result<usize, String> {
    let keys = Keys { talk: code("ControlRight"), ..Keys::default() };
    let mut tap = Box::new(Tap { input, events, keys: Arc::new(Mutex::new(keys)), port: None, observers: vec![] });
    let data = (&raw mut *tap).cast();
    unsafe {
        let port = CGEvent::tap_create(CGEventTapLocation::SessionEventTap, CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::ListenOnly, (1 << 10) | (1 << 11) | (1 << 12), Some(key_event), data)
            .ok_or("Allow Flamewake in System Settings > Privacy & Security > Input Monitoring.")?;
        let source = CFMachPort::new_run_loop_source(None, Some(&port), 0).unwrap();
        tap.port = Some(port);
        CFRunLoop::main().unwrap().add_source(Some(&source), kCFRunLoopCommonModes);
        let center = CFNotificationCenter::distributed_center().unwrap();
        for name in ["com.apple.screenIsLocked", "com.apple.screenIsUnlocked"] {
            center.add_observer(data, Some(lock_event), Some(&CFString::from_str(name)), std::ptr::null(),
                CFNotificationSuspensionBehavior::DeliverImmediately);
        }
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        for (name, launch) in [(NSWorkspaceDidLaunchApplicationNotification, true),
                               (NSWorkspaceDidTerminateApplicationNotification, false)] {
            let input = tap.input.clone();
            let block = RcBlock::new(move |note: NonNull<NSNotification>| {
                let info = note.as_ref().userInfo().unwrap();
                let app = info.objectForKey(NSWorkspaceApplicationKey).unwrap().downcast::<NSRunningApplication>().unwrap();
                let pid = app.processIdentifier();
                let mut input = input.lock().unwrap();
                if !launch { input.mine.remove(&pid); }
                else if input.last_input.is_some_and(|at| at.elapsed() <= Duration::from_secs(3)) {
                    input.mine.insert(pid);
                }
            });
            tap.observers.push(workspace.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block));
        }
    }
    Ok(Box::into_raw(tap) as usize)
}

pub(super) fn remove(ptr: usize) {
    unsafe {
        let tap = Box::from_raw(ptr as *mut Tap);
        tap.port.unwrap().invalidate();
        CFNotificationCenter::distributed_center().unwrap().remove_every_observer(ptr as *const _);
        let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
        for observer in tap.observers { workspace.removeObserver((*observer).as_ref()); }
        tap.input.lock().unwrap().release();
    }
}
