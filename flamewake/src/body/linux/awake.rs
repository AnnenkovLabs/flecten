//! Keeps the screen awake: an idle inhibitor on a 1x1 transparent overlay surface that lives while this value lives.

use super::shm::{Shm, readable};
use std::ffi::CString;
use std::os::fd::AsRawFd;
use std::sync::mpsc;
use wayrs_client::protocol::{wl_compositor::WlCompositor, wl_shm::{self, WlShm}};
use wayrs_client::{Connection, IoMode};
use wayrs_protocols::idle_inhibit_unstable_v1::ZwpIdleInhibitManagerV1;
use wayrs_protocols::wlr_layer_shell_unstable_v1::{
    ZwlrLayerShellV1, zwlr_layer_shell_v1::Layer, zwlr_layer_surface_v1 as layer_ev,
};

pub struct Awake {
    /// Dropping it ends the thread, which removes the surface.
    _stop: mpsc::Sender<()>,
}

impl Awake {
    pub fn start() -> Result<Self, String> {
        let (stop, stopped) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel();
        std::thread::spawn(move || match surface() {
            Ok(_alive) => {
                let _ = ready_tx.send(Ok(()));
                let _ = stopped.recv();
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e));
            }
        });
        ready_rx.recv().map_err(|_| "The idle inhibitor thread died.".to_string())??;
        Ok(Awake { _stop: stop })
    }
}

/// Everything that must stay alive for the inhibitor to hold.
struct Alive(#[allow(dead_code)] Connection<bool>, #[allow(dead_code)] Shm);

fn surface() -> Result<Alive, String> {
    let mut conn = Connection::<bool>::connect().map_err(|e| format!("Cannot connect to Wayland: {e}"))?;
    conn.blocking_roundtrip().map_err(|e| e.to_string())?;
    let missing = |what: &str| format!("The compositor cannot keep the screen awake: {what} is missing.");
    let compositor: WlCompositor = conn.bind_singleton(4..=6).map_err(|_| missing("wl_compositor"))?;
    let shm: WlShm = conn.bind_singleton(1..=2).map_err(|_| missing("wl_shm"))?;
    let layers: ZwlrLayerShellV1 = conn.bind_singleton(1..=4).map_err(|_| missing("zwlr_layer_shell_v1"))?;
    let inhibit: ZwpIdleInhibitManagerV1 = conn.bind_singleton(1).map_err(|_| missing("zwp_idle_inhibit_manager_v1"))?;
    let wl_surface = compositor.create_surface(&mut conn);
    let layer = layers.get_layer_surface_with_cb(&mut conn, wl_surface, None, Layer::Overlay, CString::new("flamewake").expect("no nul"), |ctx| {
        if let layer_ev::Event::Configure(c) = ctx.event {
            ctx.proxy.ack_configure(ctx.conn, c.serial);
            *ctx.state = true;
        }
    });
    layer.set_size(&mut conn, 1, 1);
    layer.set_anchor(&mut conn, layer_ev::Anchor::Top | layer_ev::Anchor::Left);
    layer.set_keyboard_interactivity(&mut conn, layer_ev::KeyboardInteractivity::None);
    // An input region with nothing in it: clicks go through.
    let region = compositor.create_region(&mut conn);
    wl_surface.set_input_region(&mut conn, Some(region));
    wl_surface.commit(&mut conn);
    let mut configured = false;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !configured {
        conn.flush(IoMode::Blocking).map_err(|e| e.to_string())?;
        if std::time::Instant::now() > end {
            return Err("The compositor did not configure the idle inhibitor surface.".into());
        }
        if readable(conn.as_raw_fd(), 100) {
            conn.recv_events(IoMode::NonBlocking).map_err(|e| e.to_string())?;
        }
        conn.dispatch_events(&mut configured);
    }
    let mut pixel = Shm::new(4).map_err(|e| e.to_string())?;
    pixel.bytes().fill(0);
    let pool = shm.create_pool(&mut conn, pixel.fd.try_clone().map_err(|e| e.to_string())?, 4);
    let buffer = pool.create_buffer(&mut conn, 0, 1, 1, 4, wl_shm::Format::Argb8888);
    pool.destroy(&mut conn);
    wl_surface.attach(&mut conn, Some(buffer), 0, 0);
    wl_surface.commit(&mut conn);
    inhibit.create_inhibitor(&mut conn, wl_surface);
    conn.blocking_roundtrip().map_err(|e| e.to_string())?;
    Ok(Alive(conn, pixel))
}
