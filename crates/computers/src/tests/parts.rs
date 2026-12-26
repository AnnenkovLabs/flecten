use std::sync::Arc;

use fl_base::testing::temp_dir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use crate::move_files::{Side, append, transfer};
use crate::move_peer::folder_name;
use crate::pairing::peer_address;
use crate::port_pipe::{PipeLink, pipe};

#[test]
fn an_address_keeps_its_code_and_plain_http_stays_local() {
    let address = peer_address(" https://box.example:8443/pair#code=ABC ").unwrap();
    assert_eq!(address.origin, "https://box.example:8443");
    assert_eq!(address.host, "box.example:8443");
    assert_eq!(address.code.as_deref(), Some("ABC"));
    assert!(address.secure);
    assert!(peer_address("http://10.0.0.2:1").is_ok());
    assert!(peer_address("http://example.com").is_err());
    assert!(peer_address("ftp://10.0.0.2").is_err());
}

#[test]
fn a_folder_name_comes_from_the_path_the_chat_had() {
    assert_eq!(folder_name(r"C:\work\..my:*app. "), "my-app");
    assert_eq!(folder_name("/"), "project");
}

#[tokio::test]
async fn a_transfer_goes_on_behind_what_arrived_before() {
    let dir = temp_dir();
    let (from, to) = (dir.join("from"), dir.join("to"));
    std::fs::create_dir_all(&from).unwrap();
    std::fs::write(from.join("code.bundle"), "0123456789").unwrap();
    let piece =
        |text: &'static str| futures_util::stream::iter([Ok::<_, std::io::Error>(text.into())]);
    let target = to.join("code.bundle");
    assert_eq!(append(&target, 0, piece("0123")).await.unwrap(), (true, 4));
    assert_eq!(append(&target, 0, piece("xx")).await.unwrap(), (false, 4));
    let files = [serde_json::from_value(serde_json::json!({
        "name": "code.bundle", "bytes": 10, "sha256": "0".repeat(64),
    }))
    .unwrap()];
    let signal = fl_base::Abort::new();
    let (from, to) = (Side::Local(from), Side::Local(to));
    transfer(&files, from, to, &signal, &|_| {}).await.unwrap();
    assert_eq!(std::fs::read_to_string(target).unwrap(), "0123456789");
}

#[derive(Debug, PartialEq)]
enum Said {
    Text(String),
    Binary(Vec<u8>),
    Close,
}

struct Heard(mpsc::UnboundedSender<Said>);

impl PipeLink for Heard {
    fn text(&self, text: String) {
        let _ = self.0.send(Said::Text(text));
    }

    fn binary(&self, data: Vec<u8>) {
        let _ = self.0.send(Said::Binary(data));
    }

    fn close(&self) {
        let _ = self.0.send(Said::Close);
    }
}

#[tokio::test]
async fn a_pipe_acknowledges_and_ends_both_directions() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (mut client, accepted) = tokio::join!(TcpStream::connect(address), listener.accept());
    let client = client.as_mut().unwrap();
    let (said, mut heard) = mpsc::unbounded_channel();
    let link = pipe(accepted.unwrap().0, Arc::new(Heard(said)));
    client.write_all(b"ping").await.unwrap();
    assert_eq!(heard.recv().await, Some(Said::Binary(b"ping".to_vec())));
    link.message_binary(b"pong");
    let mut answer = [0; 4];
    client.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"pong");
    assert_eq!(
        heard.recv().await,
        Some(Said::Text(r#"{"ack":4}"#.to_owned()))
    );
    client.shutdown().await.unwrap();
    assert_eq!(
        heard.recv().await,
        Some(Said::Text(r#"{"end":true}"#.to_owned()))
    );
    link.message_text(r#"{"end":true}"#);
    assert_eq!(heard.recv().await, Some(Said::Close));
    link.message_text(r#"{"ack":0}"#);
    assert_eq!(heard.recv().await, Some(Said::Close));
}

/// A bridge of a container engine keeps its address after the last container has stopped.
#[cfg(target_os = "linux")]
#[test]
fn a_card_nothing_is_plugged_into_is_not_offered_for_waking() {
    let told = crate::wake::hardware_addresses();
    let cards = std::fs::read_dir("/sys/class/net").unwrap().flatten();
    for card in cards.map(|card| card.path()) {
        let read = |name: &str| std::fs::read_to_string(card.join(name)).unwrap_or_default();
        if read("operstate").trim() == "down" {
            let mac = read("address").trim().to_owned();
            assert!(!told.contains(&mac), "{} {mac}", card.display());
        }
    }
}

/// The address this computer would send from is one of those it tells to others.
#[test]
fn the_card_that_leads_out_is_told_with_its_address() {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    // This only chooses the way and sends nothing; it fails on a computer without a network.
    if socket.connect("192.0.2.1:9").is_err() {
        return;
    }
    let std::net::IpAddr::V4(own) = socket.local_addr().unwrap().ip() else {
        return;
    };
    let told = crate::wake::ipv4_addresses();
    assert!(told.contains(&own), "{own} {told:?}");
}
