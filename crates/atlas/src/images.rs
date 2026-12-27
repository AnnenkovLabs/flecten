//! Pictures pasted into a page: kept beside it, so a relative address names them.

use fl_base::fs::write_atomic;
use fl_base::{Abort, BoxFuture, Error, Result};

use crate::files::{DocumentKind, checked_path, document_kind, invalid_path, locked, segment};
use crate::space::Space;

const KINDS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp"];
const LARGEST: usize = 10 * 1024 * 1024;

impl Space {
    /// Puts a picture beside the page at `page` under a name of its own and returns that name, which
    /// is also its address from the page.
    pub fn add_image<'a>(
        &'a self,
        page: &'a str,
        name: &'a str,
        bytes: Vec<u8>,
        signal: &'a Abort,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            if document_kind(page)? != DocumentKind::Page {
                return Err(invalid_path());
            }
            let (stem, kind) = name.rsplit_once('.').unwrap_or((name, ""));
            let kind = kind.to_lowercase();
            if !KINDS.contains(&kind.as_str()) {
                return Err(Error::invalid("Only a picture can be added to a page."));
            }
            if bytes.len() > LARGEST {
                return Err(Error::invalid("The picture is larger than 10 MB."));
            }
            // Kept to what a Markdown address can hold as it is.
            let stem = stem.replace(|c: char| " ()<>[]#?%\"".contains(c) || c.is_control(), "-");
            let stem = segment(&stem)?;
            let folder = page.rsplit_once('/').map_or("", |(folder, _)| folder);
            for index in 1u32.. {
                let name = match index {
                    1 => format!("{stem}.{kind}"),
                    _ => format!("{stem}-{index}.{kind}"),
                };
                let path = match folder {
                    "" => name.clone(),
                    _ => format!("{folder}/{name}"),
                };
                let file = checked_path(&self.root, Some(&path))?;
                let _lock = locked(&file, &self.locks, signal).await?;
                if !file.exists() {
                    write_atomic(&file, bytes, None, signal).await?;
                    return Ok(name);
                }
            }
            Err(invalid_path())
        })
    }
}
