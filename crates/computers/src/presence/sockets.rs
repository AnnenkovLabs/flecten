//! The sockets of the computers that added this one.

use super::*;

pub(super) struct Link {
    presence: Arc<Presence>,
    id: u64,
    socket: Socket,
    /// Dropping it ends the connection of the device.
    _device: Box<dyn DeviceConnection>,
}

impl SocketHandler for Link {
    fn text(&mut self, text: &str) {
        let frame = serde_json::from_str(text)
            .ok()
            .and_then(|value| ComputerFrame::parse(value).ok());
        if frame == Some(ComputerFrame::Ping) {
            self.socket.text(self::frame(&ComputerFrame::Pong));
        }
    }

    fn binary(&mut self, _: &[u8]) {}

    fn closed(&mut self, _: u16) {
        let mut state = lock(&self.presence.state);
        state.clients.retain(|client| client.id != self.id);
        if state.clients.is_empty() {
            state.rest();
        }
    }
}

impl Presence {
    /// What to upgrade the request of an added computer to. `connect` registers the socket with
    /// the device, so revoking the device closes it.
    pub fn socket(self: &Arc<Self>, connect: Connect) -> OpenSocket {
        let presence = Arc::clone(self);
        Box::new(move |socket: Socket| {
            let closing = socket.clone();
            let device = connect(Box::new(move || closing.close(1008, "device disconnected")));
            let id = presence.open(socket.clone());
            Box::new(Link {
                presence,
                id,
                socket,
                _device: device,
            })
        })
    }

    pub(super) fn open(&self, socket: Socket) -> u64 {
        let addresses = self.addresses();
        let hello = ComputerFrame::Hello {
            name: computer_name(),
            version: self.options.version.clone(),
            platform: platform().to_owned(),
            epoch: self.options.epoch.clone(),
            features: COMPUTER_FEATURES.map(str::to_owned).to_vec(),
            addresses: addresses.clone(),
            macs: hardware_addresses(),
        };
        socket.text(frame(&hello));
        let (id, build) = {
            let mut state = lock(&self.state);
            state.next += 1;
            let id = state.next;
            if state.watch.is_none() {
                state.addresses = addresses;
                state.watch = Some(self.watch());
            } else if !state.load.is_empty() {
                socket.text(state.load.clone());
            }
            if !state.models.is_empty() {
                socket.text(state.models.clone());
            }
            state.clients.push(Client {
                id,
                socket,
                projects: None,
                activity: String::new(),
            });
            let build = !state.building;
            if build {
                state.projects_turn += 1;
                state.projects_scheduled = false;
            }
            (id, build)
        };
        fl_base::task::spawn("computer models", self.tell_models());
        if build {
            fl_base::task::spawn("computer folders", self.tell_projects());
        }
        id
    }
}
