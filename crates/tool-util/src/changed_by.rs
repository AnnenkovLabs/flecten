//! Which other session wrote what a file holds now.

use std::path::Path;

use fl_base::BoxFuture;
use fl_base::hash::sha256_hex;
use fl_ports::Checkpoints;

/// For the error of a stale file: a sentence naming the session whose checkpoint wrote exactly what
/// the file holds now, or nothing. `display` is the path as the checkpoint recorded it.
pub fn changed_by<'a>(
    checkpoints: Option<&'a dyn Checkpoints>,
    session_id: Option<&'a str>,
    path: &'a Path,
    display: &'a str,
) -> BoxFuture<'a, String> {
    Box::pin(async move {
        let (Some(checkpoints), Ok(bytes)) = (checkpoints, tokio::fs::read(path).await) else {
            return String::new();
        };
        let hash = sha256_hex(&bytes);
        let Ok(list) = checkpoints.list().await else {
            return String::new();
        };
        list.iter()
            .filter(|entry| entry.command.as_deref().is_none_or(str::is_empty))
            .filter(|entry| {
                entry.files.iter().any(|file| {
                    file.path == display && file.after_hash.as_deref() == Some(hash.as_str())
                })
            })
            .filter_map(|entry| entry.session_id.as_deref())
            .find(|wrote| Some(*wrote) != session_id)
            .map_or_else(String::new, |wrote| {
                format!(
                    " Session {wrote} wrote what it holds now; who_changed_file says which chat that is."
                )
            })
    })
}
