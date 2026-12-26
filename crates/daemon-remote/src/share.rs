//! The relay between paired devices that share a screen: each text frame goes to all the others.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use axum::extract::Request;
use axum::response::Response;
use fl_base::Result;
use fl_daemon_core::{
    Connect, DeviceConnection, ProblemCode, Socket, SocketHandler, allow, refuse, upgrade_limited,
    upgrade_required,
};
use serde_json::json;

const MAX_SOCKETS: usize = 8;
const MAX_FRAME_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub(crate) struct Share {
    next: Mutex<u64>,
    sockets: Mutex<BTreeMap<u64, Arc<Socket>>>,
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Share {
    pub(crate) async fn upgrade(
        self: &Arc<Self>,
        request: Request,
        renew: Option<String>,
        connect: Connect,
    ) -> Result<Response> {
        allow(&request, &["GET"])?;
        if let Some(refusal) = upgrade_required(&request) {
            return Ok(refusal);
        }
        if lock(&self.sockets).len() >= MAX_SOCKETS {
            return Err(refuse(
                400,
                ProblemCode::UpgradeFailed,
                "too many share sockets",
            ));
        }
        let share = Arc::clone(self);
        let open = Box::new(move |socket: Socket| share.open(Arc::new(socket), connect));
        Ok(upgrade_limited(request, renew, MAX_FRAME_BYTES, open).await)
    }

    fn open(self: Arc<Self>, socket: Arc<Socket>, connect: Connect) -> Box<dyn SocketHandler> {
        let id = {
            let mut next = lock(&self.next);
            *next += 1;
            *next
        };
        // Added first: a device removed meanwhile closes it from within `connect`.
        {
            let mut sockets = lock(&self.sockets);
            // Several devices can pass the check of `upgrade` at once.
            if sockets.len() < MAX_SOCKETS {
                sockets.insert(id, Arc::clone(&socket));
            } else {
                socket.close(1013, "too many share sockets");
            }
        }
        let share = Arc::clone(&self);
        let connection = connect(Box::new(move || {
            share.leave(id);
            socket.close(1001, "device disconnected");
        }));
        self.announce();
        Box::new(Peer {
            share: self,
            id,
            _connection: connection,
        })
    }

    fn announce(&self) {
        let sockets = lock(&self.sockets);
        let frame = json!({ "type": "peers", "count": sockets.len() }).to_string();
        for socket in sockets.values() {
            socket.text(frame.clone());
        }
    }

    fn leave(&self, id: u64) {
        let left = lock(&self.sockets).remove(&id).is_some();
        if left {
            self.announce();
        }
    }
}

struct Peer {
    share: Arc<Share>,
    id: u64,
    _connection: Box<dyn DeviceConnection>,
}

impl SocketHandler for Peer {
    fn text(&mut self, text: &str) {
        let sockets = lock(&self.share.sockets);
        if !sockets.contains_key(&self.id) {
            return;
        }
        for (id, socket) in sockets.iter() {
            if *id != self.id {
                socket.text(text.to_owned());
            }
        }
    }

    fn binary(&mut self, _data: &[u8]) {
        if let Some(socket) = lock(&self.share.sockets).get(&self.id) {
            socket.close(1003, "expected a text frame");
        }
    }

    fn closed(&mut self, _code: u16) {
        self.share.leave(self.id);
    }
}
