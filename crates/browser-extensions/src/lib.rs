//! The extensions of the person's agent browser (stores, packages, records) and the installation
//! of the two browsers. Every package comes from the internet and is held to limits.

mod adapt;
mod archive;
mod builds;
mod crx;
mod extensions;
mod http;
mod install;
mod links;
mod manifest;
mod manifest_check;
mod pairs;
mod permissions;
mod prepare;
mod records;
mod remote_zip;
mod running;
mod sources;
mod stage;
mod unpack;
mod update;
mod zip;

pub use builds::{CamoufoxBuild, camoufox_build};
pub use crx::{Crx, chrome_id, read_crx};
pub use extensions::{Extensions, Installed};
pub use http::{Fetch, HttpFetch};
pub use install::{InstallProgress, Installer, OnProgress, parse_chrome_versions};
pub use links::{Link, entry_path, place_links};
pub use permissions::{added_permissions, permission_words, permissions_of};
pub use prepare::Prepared;
pub use remote_zip::{ZipIndex, extract_zip, read_zip_index};
pub use running::{Chrome, Loadable, NoChrome};
pub use sources::{Source, parse_source};
pub use stage::{Choice, FailedBuild, browser_name, other_mode};
pub use zip::ZipEntry;
