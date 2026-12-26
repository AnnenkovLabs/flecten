//! The connection between two processes of one computer: a socket file, or a named pipe.

use std::io;

use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc::UnboundedReceiver;

pub(super) type Reader = Box<dyn AsyncRead + Send + Unpin>;
pub(super) type Writer = Box<dyn AsyncWrite + Send + Unpin>;

/// Something to send.
pub(super) enum Outgoing {
    /// A line with its end.
    Line(std::sync::Arc<str>),
    /// Closes the connection after everything before it.
    End,
}

/// Sends what arrives until the end of the connection.
pub(super) async fn write_lines(mut writer: Writer, mut queue: UnboundedReceiver<Outgoing>) {
    while let Some(Outgoing::Line(line)) = queue.recv().await {
        if writer.write_all(line.as_bytes()).await.is_err() {
            return;
        }
    }
    // The other side may be gone already.
    let _ = writer.shutdown().await;
}

#[cfg(unix)]
pub(super) use unix::{Listener, connect};

#[cfg(unix)]
mod unix {
    use std::os::unix::fs::PermissionsExt;

    use tokio::net::{UnixListener, UnixStream};

    use super::{Reader, Writer, io};

    pub(in crate::sidecar) struct Listener(UnixListener);

    impl Listener {
        pub(in crate::sidecar) fn bind(address: &str) -> io::Result<Self> {
            let listener = UnixListener::bind(address)?;
            // Without the mode the secret still keeps others out.
            let _ = std::fs::set_permissions(address, std::fs::Permissions::from_mode(0o600));
            Ok(Self(listener))
        }

        pub(in crate::sidecar) async fn accept(&mut self) -> io::Result<(Reader, Writer)> {
            Ok(split(self.0.accept().await?.0))
        }
    }

    pub(in crate::sidecar) async fn connect(address: &str) -> io::Result<(Reader, Writer)> {
        Ok(split(UnixStream::connect(address).await?))
    }

    fn split(stream: UnixStream) -> (Reader, Writer) {
        let (reader, writer) = stream.into_split();
        (Box::new(reader), Box::new(writer))
    }
}

#[cfg(windows)]
pub(super) use windows::{Listener, connect};

#[cfg(windows)]
mod windows {
    use std::time::Duration;

    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};

    use super::{AsyncRead, AsyncWrite, Reader, Writer, io};

    const ERROR_PIPE_BUSY: i32 = 231;

    pub(in crate::sidecar) struct Listener {
        address: String,
        /// The pipe the next client opens. There is always one, so that no client finds nothing.
        next: NamedPipeServer,
    }

    impl Listener {
        pub(in crate::sidecar) fn bind(address: &str) -> io::Result<Self> {
            let next = ServerOptions::new()
                .first_pipe_instance(true)
                .create(address)?;
            Ok(Self {
                address: address.into(),
                next,
            })
        }

        pub(in crate::sidecar) async fn accept(&mut self) -> io::Result<(Reader, Writer)> {
            self.next.connect().await?;
            let next = ServerOptions::new().create(&self.address)?;
            Ok(split(std::mem::replace(&mut self.next, next)))
        }
    }

    pub(in crate::sidecar) async fn connect(address: &str) -> io::Result<(Reader, Writer)> {
        loop {
            match ClientOptions::new().open(address) {
                Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                pipe => return Ok(split(pipe?)),
            }
        }
    }

    fn split(pipe: impl AsyncRead + AsyncWrite + Send + 'static) -> (Reader, Writer) {
        let (reader, writer) = tokio::io::split(pipe);
        (Box::new(reader), Box::new(writer))
    }
}
