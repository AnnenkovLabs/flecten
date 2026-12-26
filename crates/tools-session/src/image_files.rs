//! Where the pictures of `generate_image` come from and go to.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use fl_base::{Error, Result, codes, utf16};
use fl_events::image::image_media_type;
use fl_images::{GeneratedImage, ImageInput};
use fl_ports::{SandboxPolicy, ToolContext};
use fl_tool_util::{ensure_inside, mutation_path, resolve_tool_path};
use tokio::io::AsyncWriteExt;
use unicode_segmentation::UnicodeSegmentation;

const MAX_INPUT_BYTES: u64 = 20 * 1024 * 1024;
const FOLDER: &str = "generated-images";
const EXTENSIONS: [(&str, &str); 5] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/webp", "webp"),
    ("image/gif", "gif"),
    ("image/avif", "avif"),
];
const SLUG_LENGTH: usize = 48;

/// A readable file name out of the first words of the prompt, in any script.
pub(crate) fn slug(prompt: &str) -> String {
    let mut name = String::new();
    for word in prompt.unicode_words() {
        let dash = if name.is_empty() { "" } else { "-" };
        let next = format!("{name}{dash}{}", word.to_lowercase());
        if utf16::len(&next) > SLUG_LENGTH {
            break;
        }
        name = next;
    }
    if name.is_empty() {
        "image".into()
    } else {
        name
    }
}

fn sandbox(context: &ToolContext) -> Option<std::sync::Arc<dyn SandboxPolicy>> {
    context.current_boundary().sandbox
}

/// The place asked for, or a readable name in the project's folder for generated pictures.
pub(crate) async fn output_path(
    path: Option<&str>,
    prompt: &str,
    why: Option<&str>,
    context: &ToolContext,
) -> Result<PathBuf> {
    let wanted = match path {
        None => Path::new(FOLDER).join(slug(prompt)),
        Some(folder) if folder.ends_with(['/', '\\']) => {
            Path::new(folder.trim_end_matches('\\')).join(slug(prompt))
        }
        Some(path) => PathBuf::from(path),
    };
    let path = mutation_path(
        &context.cwd,
        &wanted.to_string_lossy(),
        why,
        &context.authorized_external_paths,
    )?;
    if let Some(sandbox) = sandbox(context) {
        let decision = sandbox.check_write(&path).await;
        if !decision.allowed {
            return Err(Error::new(codes::PERMISSION_DENIED, decision.reason));
        }
    }
    let folder = tokio::fs::metadata(&path)
        .await
        .is_ok_and(|info| info.is_dir());
    Ok(if folder {
        path.join(slug(prompt))
    } else {
        path
    })
}

pub(crate) async fn read_input(input: &str, context: &ToolContext) -> Result<ImageInput> {
    let path = resolve_tool_path(&context.cwd, input);
    ensure_inside(
        &context.cwd,
        &path,
        None,
        &context.authorized_external_paths,
    )?;
    if let Some(sandbox) = sandbox(context) {
        let decision = sandbox.check_read(&path).await;
        if !decision.allowed {
            return Err(Error::new(codes::PERMISSION_DENIED, decision.reason));
        }
    }
    let info = tokio::fs::metadata(&path).await.ok();
    let Some(info) = info.filter(|info| info.is_file()) else {
        return Err(Error::new(
            codes::NOT_FOUND,
            format!("No picture at {input}"),
        ));
    };
    if info.len() > MAX_INPUT_BYTES {
        return Err(Error::new(
            codes::TOO_LARGE,
            format!("{input} is larger than 20 MiB"),
        ));
    }
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|error| Error::file("read", &path, error))?;
    let Some(media_type) = image_media_type(&bytes) else {
        return Err(Error::invalid(format!(
            "{input} is not a PNG, JPEG, WebP, GIF or AVIF picture"
        )));
    };
    Ok(ImageInput {
        bytes: bytes.into(),
        media_type: media_type.to_owned(),
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
    })
}

/// Saves next to whatever is already there: `name.png`, then `name-2.png`, and so on.
pub(crate) async fn save_image(base: &Path, image: &GeneratedImage) -> Result<PathBuf> {
    let known = base
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase());
    let typed = known.is_some_and(|known| {
        known == "jpeg" || EXTENSIONS.iter().any(|(_, extension)| *extension == known)
    });
    let stem = if typed {
        base.with_extension("")
    } else {
        base.to_path_buf()
    };
    let extension = EXTENSIONS
        .iter()
        .find(|(media, _)| *media == image.media_type)
        .map_or("png", |(_, extension)| extension);
    if let Some(parent) = base.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| Error::file("create", parent, error))?;
    }
    let mut copy = 1;
    loop {
        let mut name = stem.as_os_str().to_owned();
        if copy > 1 {
            name.push(format!("-{copy}"));
        }
        name.push(format!(".{extension}"));
        let path = PathBuf::from(name);
        let opened = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .await;
        let mut file = match opened {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                copy += 1;
                continue;
            }
            Err(error) => return Err(Error::file("create", &path, error)),
        };
        let written = match file.write_all(&image.bytes).await {
            Ok(()) => file.flush().await,
            Err(error) => Err(error),
        };
        if let Err(error) = written {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(Error::file("write", &path, error));
        }
        return Ok(path);
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;

    #[tokio::test]
    async fn pictures_are_named_from_the_prompt_and_never_overwritten() {
        assert_eq!(slug("A Red fox, jumping!"), "a-red-fox-jumping");
        assert_eq!(slug("?!"), "image");
        let dir = fl_base::testing::temp_dir();
        let image = GeneratedImage {
            bytes: Bytes::from_static(b"x"),
            media_type: "image/jpeg",
            revised_prompt: None,
        };
        let base = dir.join("fox.png");
        let first = save_image(&base, &image).await.expect("first");
        let second = save_image(&base, &image).await.expect("second");
        assert_eq!(first, dir.join("fox.jpg"));
        assert_eq!(second, dir.join("fox-2.jpg"));
    }
}
