//! Screen and window pictures through ext-image-copy-capture, on a thread and a connection of their own.
//! The screen is the active workspace of the monitor with everything on it: a layer with the rule `no_screen_share`
//! is left out of that source, while an output source would paint it black.

use super::shm::{Shm, readable};
use crate::body::{BodyEvent, Refused};
use futures_channel::mpsc::UnboundedSender;
use futures_channel::oneshot;
use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use wayrs_client::global::GlobalExt;
use wayrs_client::protocol::wl_buffer::WlBuffer;
use wayrs_client::protocol::wl_output::{self, WlOutput};
use wayrs_client::protocol::wl_shm::{self, WlShm};
use wayrs_client::core::ObjectId;
use wayrs_client::object::Proxy;
use wayrs_client::{Connection, EventCtx, IoMode};
use wayrs_protocols::ext_foreign_toplevel_list::{
    ExtForeignToplevelHandleV1, ExtForeignToplevelListV1, ext_foreign_toplevel_handle_v1 as handle_ev, ext_foreign_toplevel_list_v1 as list_ev,
};
use wayrs_protocols::ext_image_capture_source_v1::ExtForeignToplevelImageCaptureSourceManagerV1;
use wayrs_protocols::ext_image_copy_capture_v1::{
    ExtImageCopyCaptureFrameV1, ExtImageCopyCaptureManagerV1, ExtImageCopyCaptureSessionV1, ext_image_copy_capture_frame_v1 as frame_ev,
    ext_image_copy_capture_session_v1 as session_ev,
};
use wayrs_protocols::ext_workspace_v1::{
    ExtWorkspaceGroupHandleV1, ExtWorkspaceHandleV1, ExtWorkspaceManagerV1, ext_workspace_group_handle_v1 as group_ev,
    ext_workspace_handle_v1 as ws_ev, ext_workspace_manager_v1 as manager_ev,
};

mod workspace_source {
    use wayrs_protocols::ext_image_capture_source_v1::*;
    use wayrs_protocols::ext_workspace_v1::*;
    wayrs_client::generate!("src/body/linux/hyprland-workspace-image-capture-source-v1.xml");
}
use workspace_source::{HyprlandWorkspaceImageCaptureSourceManagerV1, hyprland_workspace_image_capture_source_manager_v1::CaptureMode};

const FRAME_WAIT: Duration = Duration::from_millis(500);

pub enum Source {
    /// The monitor with this name.
    Screen(String),
    Window(u64),
}

pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

pub struct Request {
    pub source: Source,
    pub reply: oneshot::Sender<Result<Picture, Refused>>,
}

#[derive(Default)]
struct Group {
    handle: Option<ExtWorkspaceGroupHandleV1>,
    outputs: Vec<ObjectId>,
    workspaces: Vec<ObjectId>,
}

#[derive(Default)]
struct State {
    outputs: Vec<(WlOutput, String)>,
    windows: Vec<(ExtForeignToplevelHandleV1, u64)>,
    groups: Vec<Group>,
    workspaces: Vec<ExtWorkspaceHandleV1>,
    /// Workspaces that are shown on their monitor.
    active: Vec<ObjectId>,
    size: (u32, u32),
    format: Option<wl_shm::Format>,
    done: bool,
    stopped: bool,
    finished: Option<bool>,
}

struct Buffer {
    size: (u32, u32),
    format: wl_shm::Format,
    shm: Shm,
    buffer: WlBuffer,
}

/// The connection to the compositor is broken.
struct Lost;

/// Starts the thread. Fails with a sentence when the compositor cannot capture.
pub fn start(events: UnboundedSender<BodyEvent>) -> Result<mpsc::Sender<Request>, String> {
    let (tx, rx) = mpsc::channel::<Request>();
    let (ready_tx, ready_rx) = mpsc::channel();
    std::thread::spawn(move || match Capture::new() {
        Ok(mut capture) => {
            let _ = ready_tx.send(Ok(()));
            while let Ok(request) = rx.recv() {
                let result = match capture.take(&request.source) {
                    Ok(r) => r,
                    Err(Lost) => {
                        let _ = events.unbounded_send(BodyEvent::Lost);
                        Err(Refused::Gone)
                    }
                };
                let _ = request.reply.send(result);
            }
        }
        Err(e) => {
            let _ = ready_tx.send(Err(e));
        }
    });
    ready_rx.recv().map_err(|_| "The screen capture thread died at start.".to_string())?.map(|()| tx)
}

struct Capture {
    conn: Connection<State>,
    state: State,
    shm: WlShm,
    copy: ExtImageCopyCaptureManagerV1,
    workspaces: HyprlandWorkspaceImageCaptureSourceManagerV1,
    windows: ExtForeignToplevelImageCaptureSourceManagerV1,
    buffer: Option<Buffer>,
}

impl Capture {
    fn new() -> Result<Self, String> {
        let missing = |what: &str| format!("The compositor cannot capture the screen: {what} is missing.");
        let mut conn = Connection::<State>::connect().map_err(|e| format!("Cannot connect to Wayland: {e}"))?;
        conn.blocking_roundtrip().map_err(|e| e.to_string())?;
        let globals = conn.globals().to_vec();
        let shm = conn.bind_singleton(1..=2).map_err(|_| missing("wl_shm"))?;
        let copy = conn.bind_singleton(1).map_err(|_| missing("ext_image_copy_capture_manager_v1"))?;
        let workspaces = conn.bind_singleton(1).map_err(|_| missing("hyprland_workspace_image_capture_source_manager_v1"))?;
        let windows = conn.bind_singleton(1).map_err(|_| missing("ext_foreign_toplevel_image_capture_source_manager_v1"))?;
        for g in globals.iter().filter(|g| g.is::<WlOutput>()) {
            g.bind_with_cb::<WlOutput, _, _>(&mut conn, 4, |ctx| {
                if let wl_output::Event::Name(name) = ctx.event {
                    ctx.state.outputs.push((ctx.proxy, name.to_string_lossy().into_owned()));
                }
            })
            .map_err(|_| missing("wl_output version 4"))?;
        }
        let _: ExtForeignToplevelListV1 = conn.bind_singleton_with_cb(1, list_cb).map_err(|_| missing("ext_foreign_toplevel_list_v1"))?;
        let _: ExtWorkspaceManagerV1 = conn.bind_singleton_with_cb(1, manager_cb).map_err(|_| missing("ext_workspace_manager_v1"))?;
        let mut state = State::default();
        conn.blocking_roundtrip().map_err(|e| e.to_string())?;
        conn.blocking_roundtrip().map_err(|e| e.to_string())?;
        conn.dispatch_events(&mut state);
        Ok(Capture { conn, state, shm, copy, workspaces, windows, buffer: None })
    }

    /// Waits until `until` is true, at most `FRAME_WAIT`.
    fn wait(&mut self, until: impl Fn(&State) -> bool) -> Result<bool, Lost> {
        let end = Instant::now() + FRAME_WAIT;
        loop {
            self.conn.dispatch_events(&mut self.state);
            if until(&self.state) {
                return Ok(true);
            }
            self.conn.flush(IoMode::Blocking).map_err(|_| Lost)?;
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(false);
            }
            if readable(self.conn.as_raw_fd(), left.as_millis() as i32 + 1) {
                match self.conn.recv_events(IoMode::NonBlocking) {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(_) => return Err(Lost),
                }
            }
        }
    }

    fn take(&mut self, source: &Source) -> Result<Result<Picture, Refused>, Lost> {
        // Brings the lists of windows and workspaces up to date.
        self.conn.blocking_roundtrip().map_err(|_| Lost)?;
        self.conn.dispatch_events(&mut self.state);
        let conn = &mut self.conn;
        let source = match source {
            Source::Screen(name) => {
                let Some((output, _)) = self.state.outputs.iter().find(|(_, n)| n == name) else { return Ok(Err(Refused::Gone)) };
                let mut shown = self.state.groups.iter().filter(|g| g.outputs.contains(&output.id())).flat_map(|g| &g.workspaces);
                let Some(id) = shown.find(|w| self.state.active.contains(w)) else { return Ok(Err(Refused::Gone)) };
                let Some(ws) = self.state.workspaces.iter().find(|w| w.id() == *id) else { return Ok(Err(Refused::Gone)) };
                self.workspaces.create_source(conn, *ws, CaptureMode::Everything)
            }
            Source::Window(id) => match self.state.windows.iter().find(|(_, i)| i == id) {
                Some((handle, _)) => self.windows.create_source(conn, *handle),
                None => return Ok(Err(Refused::Gone)),
            },
        };
        self.state.done = false;
        self.state.stopped = false;
        self.state.format = None;
        // Options 0: the pointer is not painted.
        let session = self.copy.create_session_with_cb(conn, source, Default::default(), session_cb);
        let result = self.picture(session);
        session.destroy(&mut self.conn);
        source.destroy(&mut self.conn);
        result
    }

    fn picture(&mut self, session: ExtImageCopyCaptureSessionV1) -> Result<Result<Picture, Refused>, Lost> {
        if !self.wait(|s| s.done || s.stopped)? || self.state.stopped {
            return Ok(Err(Refused::Gone));
        }
        let (size, Some(format)) = (self.state.size, self.state.format) else { return Ok(Err(Refused::Unsupported)) };
        if self.buffer.as_ref().is_none_or(|b| b.size != size || b.format != format) {
            if let Some(old) = self.buffer.take() {
                old.buffer.destroy(&mut self.conn);
            }
            let (w, h) = size;
            let Ok(shm) = Shm::new(w as usize * h as usize * 4) else { return Ok(Err(Refused::Gone)) };
            let pool = self.shm.create_pool(&mut self.conn, shm.fd.try_clone().map_err(|_| Lost)?, shm.len as i32);
            let buffer = pool.create_buffer(&mut self.conn, 0, w as i32, h as i32, w as i32 * 4, format);
            pool.destroy(&mut self.conn);
            self.buffer = Some(Buffer { size, format, shm, buffer });
        }
        self.state.finished = None;
        let frame = session.create_frame_with_cb(&mut self.conn, frame_cb);
        frame.attach_buffer(&mut self.conn, self.buffer.as_ref().expect("just made").buffer);
        frame.damage_buffer(&mut self.conn, 0, 0, size.0 as i32, size.1 as i32);
        frame.capture(&mut self.conn);
        let waited = self.wait(|s| s.finished.is_some());
        frame.destroy(&mut self.conn);
        if !waited? || self.state.finished != Some(true) {
            return Ok(Err(Refused::Gone));
        }
        let mut rgba = self.buffer.as_mut().expect("just made").shm.bytes().to_vec();
        for p in rgba.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok(Ok(Picture { w: size.0, h: size.1, rgba }))
    }
}

fn list_cb(ctx: EventCtx<State, ExtForeignToplevelListV1>) {
    if let list_ev::Event::Toplevel(handle) = ctx.event {
        ctx.conn.set_callback_for(handle, |ctx| match ctx.event {
            // Hyprland: the identifier is the stable window id in hexadecimal.
            handle_ev::Event::Identifier(id) => {
                if let Ok(id) = u64::from_str_radix(&id.to_string_lossy(), 16) {
                    ctx.state.windows.push((ctx.proxy, id));
                }
            }
            handle_ev::Event::Closed => ctx.state.windows.retain(|(h, _)| *h != ctx.proxy),
            _ => {}
        });
    }
}

fn manager_cb(ctx: EventCtx<State, ExtWorkspaceManagerV1>) {
    match ctx.event {
        manager_ev::Event::WorkspaceGroup(group) => {
            ctx.state.groups.push(Group { handle: Some(group), ..Default::default() });
            ctx.conn.set_callback_for(group, |ctx| {
                let Some(g) = ctx.state.groups.iter_mut().find(|g| g.handle == Some(ctx.proxy)) else { return };
                match ctx.event {
                    group_ev::Event::OutputEnter(o) => g.outputs.push(o),
                    group_ev::Event::OutputLeave(o) => g.outputs.retain(|x| *x != o),
                    group_ev::Event::WorkspaceEnter(w) => g.workspaces.push(w),
                    group_ev::Event::WorkspaceLeave(w) => g.workspaces.retain(|x| *x != w),
                    group_ev::Event::Removed => ctx.state.groups.retain(|g| g.handle != Some(ctx.proxy)),
                    _ => {}
                }
            });
        }
        manager_ev::Event::Workspace(ws) => {
            ctx.state.workspaces.push(ws);
            ctx.conn.set_callback_for(ws, |ctx| match ctx.event {
                ws_ev::Event::State(s) => {
                    ctx.state.active.retain(|w| *w != ctx.proxy.id());
                    if s.contains(ws_ev::State::Active) {
                        ctx.state.active.push(ctx.proxy.id());
                    }
                }
                ws_ev::Event::Removed => {
                    ctx.state.active.retain(|w| *w != ctx.proxy.id());
                    ctx.state.workspaces.retain(|w| *w != ctx.proxy);
                }
                _ => {}
            })
        }
        _ => {}
    }
}

fn session_cb(ctx: EventCtx<State, ExtImageCopyCaptureSessionV1>) {
    match ctx.event {
        session_ev::Event::BufferSize(s) => ctx.state.size = (s.width, s.height),
        session_ev::Event::ShmFormat(f) => {
            if ctx.state.format.is_none() && matches!(f, wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888) {
                ctx.state.format = Some(f);
            }
        }
        session_ev::Event::Done => ctx.state.done = true,
        session_ev::Event::Stopped => ctx.state.stopped = true,
        _ => {}
    }
}

fn frame_cb(ctx: EventCtx<State, ExtImageCopyCaptureFrameV1>) {
    match ctx.event {
        frame_ev::Event::Ready => ctx.state.finished = Some(true),
        frame_ev::Event::Failed(_) => ctx.state.finished = Some(false),
        _ => {}
    }
}
