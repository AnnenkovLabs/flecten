//! The glass: one layer-shell surface over the whole monitor for the pen's wgpu. Made with libwayland (the `system` feature of
//! wayland-client) because wgpu needs the real `wl_display` and `wl_surface` pointers.

use crate::body::{BodyEvent, Glass, Pane};
use futures_channel::mpsc::UnboundedSender;
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle, WindowHandle};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

/// How long a remap waits for the compositor's configure. Hyprland answers in about a millisecond.
const CONFIGURE_WAIT: Duration = Duration::from_millis(100);
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_output::{self, WlOutput}, wl_region::WlRegion, wl_registry::WlRegistry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

struct State {
    /// Logical size from the first configure.
    size: Option<(u32, u32)>,
    closed: bool,
    /// How many configures were answered.
    configures: Arc<AtomicU64>,
    outputs: Vec<(WlOutput, String)>,
}

pub struct GlassPane {
    connection: Connection,
    surface: WlSurface,
    configures: Arc<AtomicU64>,
    shown: AtomicBool,
    display: NonNull<c_void>,
    raw_surface: NonNull<c_void>,
}

// libwayland objects are thread safe, the pointers are only handed to wgpu.
unsafe impl Send for GlassPane {}
unsafe impl Sync for GlassPane {}

impl HasDisplayHandle for GlassPane {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe { DisplayHandle::borrow_raw(RawDisplayHandle::Wayland(WaylandDisplayHandle::new(self.display))) })
    }
}

impl HasWindowHandle for GlassPane {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Wayland(WaylandWindowHandle::new(self.raw_surface))) })
    }
}

impl Pane for GlassPane {
    /// The caller must not present while the surface is hidden. A hidden layer surface is unconfigured: showing it again is an
    /// empty commit, and the next present may follow only after the compositor's configure was answered. That takes a millisecond.
    fn show(&self, on: bool) {
        if self.shown.swap(on, SeqCst) == on {
            return;
        }
        if on {
            let before = self.configures.load(SeqCst);
            self.surface.commit();
            let _ = self.connection.flush();
            let end = Instant::now() + CONFIGURE_WAIT;
            while self.configures.load(SeqCst) == before && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(1));
            }
        } else {
            self.surface.attach(None, 0, 0);
            self.surface.commit();
            let _ = self.connection.flush();
        }
    }
}

/// Makes the surface and waits for its size. `monitor` is the name of the output, `size` its physical pixels.
pub fn start(monitor: &str, size: (u32, u32), scale: f64, origin: (f64, f64), events: UnboundedSender<BodyEvent>) -> Result<Glass, String> {
    let connection = Connection::connect_to_env().map_err(|e| format!("Cannot connect to Wayland: {e}"))?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let missing = |what: &str| format!("The compositor cannot show the overlay: {what} is missing.");
    let configures = Arc::new(AtomicU64::new(0));
    let mut state = State { size: None, closed: false, configures: configures.clone(), outputs: Vec::new() };
    let compositor: WlCompositor = globals.bind(&qh, 4..=6, ()).map_err(|_| missing("wl_compositor"))?;
    let layers: ZwlrLayerShellV1 = globals.bind(&qh, 1..=4, ()).map_err(|_| missing("zwlr_layer_shell_v1"))?;
    let viewporter: WpViewporter = globals.bind(&qh, 1..=1, ()).map_err(|_| missing("wp_viewporter"))?;
    for g in globals.contents().clone_list().iter().filter(|g| g.interface == "wl_output" && g.version >= 4) {
        let _: WlOutput = globals.registry().bind(g.name, 4, &qh, ());
    }
    queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
    let output = state.outputs.iter().find(|(_, n)| n == monitor).map(|(o, _)| o.clone());

    let surface = compositor.create_surface(&qh, ());
    let layer = layers.get_layer_surface(&surface, output.as_ref(), Layer::Overlay, "flamewake".into(), &qh, ());
    layer.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
    layer.set_size(0, 0);
    layer.set_exclusive_zone(-1);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    // An input region with nothing in it: clicks go to the windows below.
    let region: WlRegion = compositor.create_region(&qh, ());
    surface.set_input_region(Some(&region));
    region.destroy();
    surface.commit();
    let (logical_w, logical_h) = loop {
        if let Some(size) = state.size {
            break size;
        }
        queue.blocking_dispatch(&mut state).map_err(|e| e.to_string())?;
    };
    // The picture is `size` physical pixels, the viewport maps it one to one onto the logical size, also at fractional scales.
    let viewport = viewporter.get_viewport(&surface, &qh, ());
    viewport.set_destination(logical_w as i32, logical_h as i32);
    surface.commit();
    connection.flush().map_err(|e| e.to_string())?;

    let display = NonNull::new(connection.backend().display_ptr().cast::<c_void>()).ok_or("The Wayland display has no pointer.")?;
    let raw_surface = NonNull::new(surface.id().as_ptr().cast::<c_void>()).ok_or("The Wayland surface has no pointer.")?;
    let pane = GlassPane { connection: connection.clone(), surface, configures, shown: AtomicBool::new(false), display, raw_surface };
    std::thread::spawn(move || {
        // Keeps the objects alive and answers the compositor for as long as the program lives.
        let _keep = (layer, viewport, viewporter, layers, compositor);
        while !state.closed && queue.blocking_dispatch(&mut state).is_ok() {}
        let _ = events.unbounded_send(BodyEvent::Lost);
    });
    let (x, y) = origin;
    Ok(Glass { pane: Arc::new(pane), w: size.0, h: size.1, scale, x, y })
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for State {
    fn event(state: &mut Self, layer: &ZwlrLayerSurfaceV1, event: zwlr_layer_surface_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                layer.ack_configure(serial);
                state.configures.fetch_add(1, SeqCst);
                state.size.get_or_insert((width, height));
            }
            zwlr_layer_surface_v1::Event::Closed => state.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for State {
    fn event(state: &mut Self, output: &WlOutput, event: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Name { name } = event {
            state.outputs.push((output.clone(), name));
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: wayland_client::protocol::wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

macro_rules! ignore_events {
    ($($proxy:ty),*) => {$(
        impl Dispatch<$proxy, ()> for State {
            fn event(_: &mut Self, _: &$proxy, _: <$proxy as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore_events!(WlCompositor, WlSurface, WlRegion, ZwlrLayerShellV1, WpViewporter, WpViewport);
