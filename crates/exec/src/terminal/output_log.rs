use std::path::{Path, PathBuf};
use std::sync::Arc;

use fl_base::redact::RedactionStream;
use fl_base::{BoxFuture, Error, Result};
use fl_ports::{OutputChannel, OutputFile, OutputGuard, TextSink};
use tokio::fs::{File, OpenOptions};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;

/// The output of one command on disk, without secrets. Pieces are written one after another, and a
/// reader that waits for `write` holds at most one piece in memory.
pub struct ProcessOutputLog {
    path: PathBuf,
    writer: Arc<Mutex<Writer>>,
}

struct Writer {
    file: File,
    clean: Clean,
    on_output: Option<TextSink>,
}

/// A guard shows nothing before it has seen everything; redaction works as the text comes.
enum Clean {
    Guard(Box<dyn OutputGuard>),
    Redact {
        stdout: Box<RedactionStream>,
        stderr: Box<RedactionStream>,
    },
}

impl ProcessOutputLog {
    /// A new file in `directory` that only this user can read. `on_output` gets the same clean text
    /// as the file. With a `guard` both get it when the log is closed.
    pub fn open(
        directory: &Path,
        secrets: &[String],
        on_output: Option<TextSink>,
        guard: Option<Box<dyn OutputGuard>>,
    ) -> BoxFuture<'static, Result<Self>> {
        let directory = directory.to_owned();
        let clean = match guard {
            Some(guard) => Clean::Guard(guard),
            None => Clean::Redact {
                stdout: Box::new(RedactionStream::new(secrets)),
                stderr: Box::new(RedactionStream::new(secrets)),
            },
        };
        Box::pin(async move {
            tokio::fs::create_dir_all(&directory)
                .await
                .map_err(|error| Error::file("create", &directory, error))?;
            let path = directory.join(format!("bash-{}.log", fl_base::hash::uuid()));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            options.mode(0o600);
            let file = options
                .open(&path)
                .await
                .map_err(|error| Error::file("create", &path, error))?;
            Ok(Self {
                path,
                writer: Arc::new(Mutex::new(Writer {
                    file,
                    clean,
                    on_output,
                })),
            })
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Resolves once the clean part of the text is handed to the system.
    pub fn write<'a>(&'a self, text: &'a str, channel: OutputChannel) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let mut writer = self.writer.lock().await;
            let clean = match (&mut writer.clean, channel) {
                (Clean::Guard(guard), _) => {
                    guard.push(text, channel);
                    return Ok(());
                }
                (Clean::Redact { stdout, .. }, OutputChannel::Stdout) => stdout.push(text),
                (Clean::Redact { stderr, .. }, OutputChannel::Stderr) => stderr.push(text),
            };
            writer.put(&clean).await
        })
    }

    /// Writes what was held back and brings the file to the disk.
    pub fn close(&self) -> BoxFuture<'static, Result<()>> {
        let writer = self.writer.clone();
        Box::pin(async move {
            let mut writer = writer.lock().await;
            let held = match &mut writer.clean {
                Clean::Guard(guard) => [guard.finish(), String::new()],
                Clean::Redact { stdout, stderr } => [stdout.finish(), stderr.finish()],
            };
            for text in held {
                writer.put(&text).await?;
            }
            Ok(writer.file.sync_all().await?)
        })
    }
}

impl OutputFile for ProcessOutputLog {
    fn path(&self) -> &Path {
        self.path()
    }

    fn write<'a>(&'a self, text: &'a str, channel: OutputChannel) -> BoxFuture<'a, Result<()>> {
        self.write(text, channel)
    }

    fn close(&self) -> BoxFuture<'static, Result<()>> {
        self.close()
    }
}

impl Writer {
    async fn put(&mut self, text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        self.file.write_all(text.as_bytes()).await?;
        self.file.flush().await?;
        if let Some(on_output) = &self.on_output {
            on_output(text);
        }
        Ok(())
    }
}
