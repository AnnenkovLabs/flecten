use std::{sync::Arc, time::{Duration, Instant}}; use http_body_util::{BodyExt, Full}; use bytes::Bytes;
const H: &str = "api.fireworks.ai";
#[compio::main]
async fn main() {
    rustls_graviola::default_provider().install_default().unwrap();
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let mut cfg = rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth(); cfg.alpn_protocols = vec![b"h2".to_vec()];
    let tcp = compio::net::TcpStream::connect((H, 443)).await.unwrap(); tcp.set_nodelay(true).unwrap();
    let tls = compio::tls::TlsConnector::from(Arc::new(cfg)).connect(H, tcp).await.unwrap();
    let (mut tx, conn) = hyper::client::conn::http2::handshake(cyper_core::CompioExecutor, cyper_core::HyperStream::new_tls(tls)).await.unwrap();
    compio::runtime::spawn(async move { let _ = conn.await; }).detach();
    let rq = |n: usize| hyper::Request::post(format!("https://{H}/inference/v1/chat/completions")).header("content-type", "application/json").body(Full::new(Bytes::from(format!("{{\"messages\":[{{\"role\":\"user\",\"content\":\"{}\"}}],\"model\":\"none\"}}", "a".repeat(n))))).unwrap();
    for n in [10usize, 250_000] { let mut v = vec![];
        for _ in 0..8 { let t = Instant::now(); tx.ready().await.unwrap(); let r = tx.send_request(rq(n)).await.unwrap(); let _ = r.into_body().collect().await; v.push(t.elapsed().as_secs_f64() * 1e3); }
        v.sort_by(f64::total_cmp); println!("compio+hyper nodelay body {n:>6}: median {:.0} min {:.0} max {:.0}", v[4], v[0], v[7]); }
    let t = Instant::now(); let _ = compio::time::timeout(Duration::from_millis(15), tx.send_request(rq(250_000))).await; let c = t.elapsed();
    let t = Instant::now(); let r = tx.send_request(rq(10)).await.unwrap(); println!("cancel after {c:?}, next on same connection: {} in {:?}", r.status(), t.elapsed());
}
