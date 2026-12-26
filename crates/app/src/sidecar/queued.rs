//! Output that never waits for its reader: a program that reads slowly must not stop the work.

use std::io::{self, Write};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

enum Step {
    Line(Vec<u8>),
    Told(Sender<()>),
}

/// Collects what is written and hands it to its thread at every flush.
pub(super) struct Queued {
    line: Vec<u8>,
    steps: Sender<Step>,
}

/// The other end, for the last moment of the process.
pub(super) struct Rest(Sender<Step>);

/// Writes to `target` from a thread of its own.
pub(super) fn queued(target: Box<dyn Write + Send>) -> io::Result<(Queued, Rest)> {
    let (steps, waiting) = channel();
    std::thread::Builder::new()
        .name("output".to_owned())
        .spawn(move || write_all(target, &waiting))?;
    let line = Vec::new();
    let rest = Rest(steps.clone());
    Ok((Queued { line, steps }, rest))
}

fn write_all(mut target: Box<dyn Write + Send>, waiting: &Receiver<Step>) {
    for step in waiting {
        // Nobody is left to hear of a failure.
        match step {
            Step::Line(line) => drop(target.write_all(&line).and_then(|()| target.flush())),
            Step::Told(done) => drop(done.send(())),
        }
    }
}

impl Write for Queued {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.line.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let line = std::mem::take(&mut self.line);
        self.steps
            .send(Step::Line(line))
            .map_err(|_| io::ErrorKind::BrokenPipe.into())
    }
}

impl Rest {
    /// Waits until everything so far is written, but not for a reader that has stopped.
    pub fn written(&self, limit: Duration) {
        let (done, told) = channel();
        if self.0.send(Step::Told(done)).is_ok() {
            let _ = told.recv_timeout(limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lets nothing through before the test allows it.
    struct Slow(Receiver<()>, Sender<Vec<u8>>);

    impl Write for Slow {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let _ = self.0.recv();
            let _ = self.1.send(bytes.to_vec());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_reader_that_stopped_holds_nobody_up_and_gets_every_line_later() {
        let ((allow, allowed), (send, written)) = (channel(), channel());
        let (mut output, rest) = queued(Box::new(Slow(allowed, send))).unwrap();
        for line in ["one\n", "two\n"] {
            output.write_all(line.as_bytes()).unwrap();
            output.flush().unwrap();
        }
        rest.written(Duration::from_millis(1));
        assert!(written.try_recv().is_err());
        drop(allow);
        rest.written(Duration::from_secs(10));
        assert_eq!(written.try_iter().collect::<Vec<_>>(), [b"one\n", b"two\n"]);
    }
}
