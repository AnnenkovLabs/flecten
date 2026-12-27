use super::*;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use futures_channel::mpsc::{self, UnboundedSender};
use futures_util::StreamExt;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, rc::Retained, runtime::AnyObject};
use objc2_app_kit::*;
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_foundation::{CGPoint, CGRect, CGSize, CFString};
use objc2_core_graphics::*;
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString, ns_string};
use objc2_quartz_core::CAMetalLayer;
use objc2_screen_capture_kit::*;
use raw_window_handle::*;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod audio;
mod input;
mod tap;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(kind: &CFString, level: u32, name: &CFString, id: &mut u32) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}

pub struct Body {
    screen: (Rect, f64),
    input: Arc<Mutex<input::Input>>,
    tap: usize,
    assertion: Mutex<u32>,
}

fn rect(r: CGRect) -> Rect {
    Rect { x: r.origin.x, y: r.origin.y, w: r.size.width, h: r.size.height }
}

fn front() -> i32 {
    let mut pid = 0;
    DispatchQueue::main().exec_sync(|| {
        if let Some(app) = NSWorkspace::sharedWorkspace().frontmostApplication() {
            pid = app.processIdentifier();
        }
    });
    pid
}

struct Surface {
    window: Window,
    pid: i32,
    layer: i32,
}

fn surfaces() -> Vec<Surface> {
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionAll, 0) else {
        return Vec::new();
    };
    let mut windows = Vec::new();
    for i in 0..list.count() {
        let dict = unsafe { &*list.value_at_index(i).cast::<NSDictionary<NSString, AnyObject>>() };
        let number = |key| dict.objectForKey(key).and_then(|n| n.downcast::<NSNumber>().ok())
            .map_or(0, |n| n.longLongValue());
        let string = |key| dict.objectForKey(key).and_then(|s| s.downcast::<NSString>().ok())
            .map_or_else(String::new, |s| s.to_string());
        let pid = number(ns_string!("kCGWindowOwnerPID")) as i32;
        if pid == std::process::id() as i32 { continue }
        let bounds = dict.objectForKey(ns_string!("kCGWindowBounds")).unwrap();
        let bounds = unsafe { Retained::cast_unchecked::<NSDictionary<NSString, NSNumber>>(bounds) };
        let dim = |key| bounds.objectForKey(key).unwrap().doubleValue();
        windows.push(Surface {
            pid, layer: number(ns_string!("kCGWindowLayer")) as i32,
            window: Window {
                id: number(ns_string!("kCGWindowNumber")) as u64,
                app: string(ns_string!("kCGWindowOwnerName")),
                title: string(ns_string!("kCGWindowName")),
                rect: Rect { x: dim(ns_string!("X")), y: dim(ns_string!("Y")),
                    w: dim(ns_string!("Width")), h: dim(ns_string!("Height")) },
                visible: number(ns_string!("kCGWindowIsOnscreen")) != 0,
                mine: false, user: false, agent: false,
            },
        });
    }
    windows.sort_by_key(|s| !s.window.visible);
    windows
}

impl Body {
    pub async fn start(events: UnboundedSender<BodyEvent>) -> Result<Self, String> {
        if !unsafe { AXIsProcessTrusted() } {
            return Err("Allow Flamewake in System Settings > Privacy & Security > Accessibility.".into());
        }
        if !CGPreflightScreenCaptureAccess() {
            return Err("Allow Flamewake in System Settings > Privacy & Security > Screen Recording.".into());
        }
        let input = Arc::new(Mutex::new(input::Input::default()));
        let mut result = None;
        DispatchQueue::main().exec_sync(|| {
            let screen = NSScreen::screens(MainThreadMarker::new().unwrap()).objectAtIndex(0);
            result = Some(((rect(screen.frame()), screen.backingScaleFactor()), tap::install(events, input.clone())));
        });
        let (screen, tap) = result.unwrap();
        Ok(Self { screen, input, tap: tap?, assertion: Mutex::new(0) })
    }

    pub fn screen(&self) -> (Rect, f64) {
        self.screen
    }

    pub async fn windows(&self) -> Result<Vec<Window>, Refused> {
        let mut user = Some(front());
        let all = surfaces();
        let input = self.input.lock().unwrap();
        Ok(all.into_iter().filter(|s| s.layer == 0).map(|s| {
            let mut w = s.window;
            w.user = w.visible && user == Some(s.pid);
            if w.user { user = None }
            w.mine = input.mine.contains(&s.pid);
            w.agent = input.keyboard.is_some_and(|t| t.id == w.id);
            w
        }).collect())
    }

    pub async fn look(&self, look: Look) -> Result<Frame, Refused> {
        let (tx, mut rx) = mpsc::unbounded();
        unsafe {
            let content = RcBlock::new(move |content: *mut SCShareableContent, _: *mut NSError| {
                let Some(content) = content.as_ref() else {
                    let _ = tx.unbounded_send(Err(Refused::Unsupported));
                    return;
                };
                let windows = content.windows();
                let (filter, area) = match look {
                    Look::Screen => {
                        let Some(display) = content.displays().iter().find(|d| d.displayID() == CGMainDisplayID()) else {
                            let _ = tx.unbounded_send(Err(Refused::Gone));
                            return;
                        };
                        let own: Vec<_> = windows.iter().filter(|w| w.owningApplication()
                            .is_some_and(|a| a.processID() == std::process::id() as i32)).collect();
                        let filter = SCContentFilter::initWithDisplay_excludingWindows(
                            SCContentFilter::alloc(), &display, &NSArray::from_retained_slice(&own));
                        (filter, rect(display.frame()))
                    }
                    Look::Window(id) => {
                        let Some(window) = windows.iter().find(|w| w.windowID() as u64 == id) else {
                            let _ = tx.unbounded_send(Err(Refused::Gone));
                            return;
                        };
                        (SCContentFilter::initWithDesktopIndependentWindow(
                            SCContentFilter::alloc(), &window), rect(window.frame()))
                    }
                };
                let scale = filter.pointPixelScale() as f64;
                let config = SCStreamConfiguration::new();
                config.setWidth((area.w * scale).round() as usize);
                config.setHeight((area.h * scale).round() as usize);
                config.setShowsCursor(false);
                config.setIgnoreShadowsSingleWindow(true);
                let tx = tx.clone();
                let done = RcBlock::new(move |image: *mut CGImage, _: *mut NSError| {
                    let frame = image.as_ref().and_then(|image| pixels(look, area, image));
                    let _ = tx.unbounded_send(frame.ok_or(Refused::Unsupported));
                });
                SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                    &filter, &config, Some(&done));
            });
            SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                false, false, &content);
        }
        // The system may keep the block and never call it.
        compio::time::timeout(Duration::from_secs(5), rx.next()).await.map_err(|_| Refused::NoAnswer)?.ok_or(Refused::Unsupported)?
    }

    pub fn glass(&self) -> Result<Glass, String> {
        let (area, scale) = self.screen;
        let mut pane = None;
        DispatchQueue::main().exec_sync(|| {
            let mtm = MainThreadMarker::new().unwrap();
            let screen = NSScreen::screens(mtm).objectAtIndex(0);
            let panel = NSPanel::initWithContentRect_styleMask_backing_defer(NSPanel::alloc(mtm),
                screen.frame(), NSWindowStyleMask::NonactivatingPanel, NSBackingStoreType::Buffered, false);
            unsafe { panel.setReleasedWhenClosed(false) };
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            panel.setHasShadow(false);
            panel.setIgnoresMouseEvents(true);
            panel.setHidesOnDeactivate(false);
            panel.setSharingType(NSWindowSharingType::None);
            panel.setLevel(NSMainMenuWindowLevel + 1);
            panel.setCollectionBehavior(NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::IgnoresCycle);
            let view = panel.contentView().unwrap();
            let layer = CAMetalLayer::layer();
            layer.setOpaque(false);
            layer.setContentsScale(scale);
            view.setLayer(Some(&layer));
            view.setWantsLayer(true);
            pane = Some(Panel { panel: Retained::into_raw(panel) as usize, view: Retained::as_ptr(&view) as usize });
        });
        Ok(Glass { pane: Arc::new(pane.unwrap()), scale, x: area.x, y: area.y,
            w: (area.w * scale) as u32, h: (area.h * scale) as u32 })
    }

    pub fn awake(&self, on: bool) {
        let mut id = self.assertion.lock().unwrap();
        unsafe {
            if on && *id == 0 {
                IOPMAssertionCreateWithName(&CFString::from_str("PreventUserIdleDisplaySleep"),
                    255, &CFString::from_str("Flamewake"), &mut id);
            } else if !on && *id != 0 {
                IOPMAssertionRelease(std::mem::take(&mut *id));
            }
        }
    }

    pub async fn shortcuts(&self) -> String {
        "Meta+Space Spotlight\nMeta+Tab Switch apps\nMeta+Shift+3 Screenshot\nMeta+Shift+4 Capture selection\nMeta+C Copy\nMeta+V Paste\nMeta+W Close window\nMeta+Q Quit app".into()
    }
}

impl Drop for Body {
    fn drop(&mut self) {
        self.awake(false);
        let tap = self.tap;
        DispatchQueue::main().exec_async(move || tap::remove(tap));
    }
}

fn pixels(look: Look, area: Rect, image: &CGImage) -> Option<Frame> {
    let (w, h) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let mut rgba = vec![0; w * h * 4];
    let space = CGColorSpace::new_device_rgb()?;
    let ctx = unsafe { CGBitmapContextCreate(rgba.as_mut_ptr().cast(), w, h, 8, 4*w,
        Some(&space), CGImageAlphaInfo::PremultipliedLast.0) }?;
    CGContext::draw_image(Some(&ctx), CGRect::new(CGPoint::new(0., 0.), CGSize::new(w as f64, h as f64)), Some(image));
    drop(ctx);
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u16;
        if a != 0 && a != 255 {
            for c in &mut p[..3] { *c = (*c as u16 * 255 / a) as u8 }
        }
    }
    Some(Frame { look, area, w: w as u32, h: h as u32, rgba })
}

struct Panel {
    panel: usize,
    view: usize,
}

impl HasWindowHandle for Panel {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = AppKitWindowHandle::new(NonNull::new(self.view as *mut _).unwrap());
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}

impl HasDisplayHandle for Panel {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::appkit())
    }
}

impl Pane for Panel {
    fn show(&self, on: bool) {
        let ptr = self.panel;
        DispatchQueue::main().exec_async(move || {
            let panel = unsafe { &*(ptr as *const NSPanel) };
            if on { panel.orderFrontRegardless() } else { panel.orderOut(None) }
        });
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        let ptr = self.panel;
        DispatchQueue::main().exec_async(move || unsafe {
            Retained::from_raw(ptr as *mut NSPanel).unwrap().close();
        });
    }
}

pub fn needs() -> Vec<(&'static str, bool)> {
    let mic = unsafe { AVCaptureDevice::authorizationStatusForMediaType(AVMediaTypeAudio.unwrap()) };
    vec![("accessibility", unsafe { AXIsProcessTrusted() }), ("screen", CGPreflightScreenCaptureAccess()),
        ("microphone", mic == AVAuthorizationStatus::Authorized)]
}

pub fn fix(need: &str) -> Result<(), String> {
    let pane = match need {
        "accessibility" => "Accessibility",
        "screen" => {
            if CGRequestScreenCaptureAccess() { return Ok(()) }
            "ScreenCapture"
        }
        "microphone" => unsafe {
            let audio = AVMediaTypeAudio.unwrap();
            if AVCaptureDevice::authorizationStatusForMediaType(audio) == AVAuthorizationStatus::NotDetermined {
                let (tx, rx) = std::sync::mpsc::channel();
                AVCaptureDevice::requestAccessForMediaType_completionHandler(audio,
                    &RcBlock::new(move |ok: objc2::runtime::Bool| { let _ = tx.send(ok.as_bool()); }));
                if rx.recv() == Ok(true) { return Ok(()) }
            }
            "Microphone"
        },
        _ => return Err(need.into()),
    };
    let url = format!("x-apple.systempreferences:com.apple.preference.security?Privacy_{pane}");
    let status = std::process::Command::new("open").arg(url).stdout(std::process::Stdio::null()).status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(status.to_string()) }
}

pub struct Mic {
    engine: Retained<objc2_avf_audio::AVAudioEngine>,
}
