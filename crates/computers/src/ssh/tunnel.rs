//! The port forward that stays open while a computer is connected.

use super::*;

/// A forwarding of a local port; dropping it ends it.
pub struct SshTunnel {
    pub url: String,
    closed: tokio::sync::watch::Receiver<bool>,
    // Ends the process when dropped.
    _stop: tokio::sync::oneshot::Sender<()>,
}

impl SshTunnel {
    /// Resolves once `ssh` ended.
    pub fn closed(&self) -> BoxFuture<'static, ()> {
        let mut closed = self.closed.clone();
        Box::pin(async move {
            let _ = closed.wait_for(|over| *over).await;
        })
    }
}

/// Listens on a loopback port for a moment and returns it; 0 picks a free one.
pub(super) async fn borrow(port: u16) -> Result<u16> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    Ok(listener.local_addr()?.port())
}

pub(super) async fn connects(port: u16) -> bool {
    let attempt = TcpStream::connect(("127.0.0.1", port));
    matches!(timeout(Duration::from_secs(1), attempt).await, Ok(Ok(_)))
}

/// Forwards a free local port to the loopback `port` of `host` until dropped or aborted.
pub fn open_tunnel(
    host: &str,
    port: u16,
    env: &SshEnv,
    signal: &Abort,
) -> BoxFuture<'static, Result<SshTunnel>> {
    let host = host.to_owned();
    let env = Arc::clone(env);
    let signal = signal.clone();
    Box::pin(async move {
        let limit = Abort::timeout(TUNNEL);
        let mut attempt = 1;
        loop {
            signal.check()?;
            let local = borrow(0).await?;
            let forward = format!("127.0.0.1:{local}:127.0.0.1:{port}");
            // Through a shared master the forwarding would stay after this process is gone.
            let options = [
                "-N",
                "-o",
                "ExitOnForwardFailure=yes",
                "-o",
                "ControlPath=none",
                "-L",
                &forward,
            ];
            let mut child = start(&host, &options, &[], &env, Stdio::null())?;
            let stderr = child.stderr.take();
            let errors = Arc::new(std::sync::Mutex::new(String::new()));
            let kept = Arc::clone(&errors);
            let read = fl_base::task::spawn(
                "ssh tunnel errors",
                Box::pin(async move {
                    drain(stderr, |text| {
                        let mut errors = crate::util::lock(&kept);
                        errors.push_str(text);
                        *errors = tail(&errors, 4096).to_owned();
                    })
                    .await;
                }),
            );
            let mut status = child.try_wait()?;
            while status.is_none() && !limit.is_aborted() && !signal.is_aborted() {
                if connects(local).await && child.try_wait()?.is_none() {
                    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
                    let (over, closed) = tokio::sync::watch::channel(false);
                    let signal = signal.clone();
                    fl_base::task::spawn(
                        "ssh tunnel",
                        Box::pin(async move {
                            tokio::select! {
                                _ = child.wait() => {}
                                _ = stopped => {}
                                _ = signal.cancelled() => {}
                            }
                            let _ = child.kill().await;
                            over.send_replace(true);
                        }),
                    );
                    return Ok(SshTunnel {
                        url: format!("http://127.0.0.1:{local}"),
                        closed,
                        _stop: stop,
                    });
                }
                sleep(Duration::from_millis(100)).await;
                status = child.try_wait()?;
            }
            let late = status.is_none();
            let _ = child.kill().await;
            let _ = timeout(DRAIN, read).await;
            signal.check()?;
            let errors = crate::util::lock(&errors).clone();
            if late {
                return Err(failure(ComputerErrorCode::SshUnreachable, &errors));
            }
            // Something else may have taken the port before `ssh` could listen on it.
            if borrow(local).await.is_err() && attempt < 3 {
                attempt += 1;
                continue;
            }
            let reason = if status.and_then(|status| status.code()) == Some(255) {
                ssh_failure(&errors)
            } else {
                ComputerErrorCode::SshUnreachable
            };
            return Err(failure(reason, &errors));
        }
    })
}
