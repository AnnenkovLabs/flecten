//! The pinned Camoufox releases.

pub(crate) const CAMOUFOX_VERSION: &str = "159.0-beta.52";
/// The system, the release's name for it, the size of its zip and SHA-256 of its central directory.
const CAMOUFOX_BUILDS: &[(&str, &str, &str, u64, &str)] = &[
    (
        "linux",
        "x86_64",
        "lin.x86_64",
        1_736_927_675,
        "cbe8d517d66157fb2d93df37552062ef329496cfd02408e187716378ee0a8eed",
    ),
    (
        "linux",
        "aarch64",
        "lin.arm64",
        1_729_406_654,
        "95d252fcc92429f53ca72628686c081847b6b19cc18783738a35d501db73d55d",
    ),
    (
        "macos",
        "x86_64",
        "mac.x86_64",
        1_735_150_668,
        "be5c2058e8ebcb888ea708596cd6bb0712195c24f094261bddf2fb2aeb457fc1",
    ),
    (
        "macos",
        "aarch64",
        "mac.arm64",
        1_727_104_639,
        "d2bb5c4101d124304e4205597dd7536f2b9f1af6dd9b1c7237b0bd1f3f3343b7",
    ),
    (
        "windows",
        "x86_64",
        "win.x86_64",
        1_751_915_848,
        "179d1cb1ef315bb954dda86a8c00299600d140d094924cc20f8f4d4f12299536",
    ),
];

/// The pinned release for one system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CamoufoxBuild {
    pub url: String,
    pub size: u64,
    pub sha256: String,
    /// The program, and the folder of the bundled fonts, inside the archive.
    pub binary: &'static str,
    pub fonts: &'static str,
}

/// `os` and `arch` as `std::env::consts` names them.
pub fn camoufox_build(os: &str, arch: &str) -> Option<CamoufoxBuild> {
    // There is no Windows arm64 build; the x86_64 one runs there.
    let arch = if os == "windows" { "x86_64" } else { arch };
    let found = CAMOUFOX_BUILDS
        .iter()
        .find(|build| build.0 == os && build.1 == arch)?;
    let (binary, fonts) = match os {
        "macos" => (
            "Camoucat.app/Contents/MacOS/camoucat",
            "Camoucat.app/Contents/Resources/fonts",
        ),
        "windows" => ("camoucat.exe", "fonts"),
        _ => ("camoucat-bin", "fonts"),
    };
    Some(CamoufoxBuild {
        url: format!(
            "https://github.com/daijro/camoufox/releases/download/v{CAMOUFOX_VERSION}/camoucat-{CAMOUFOX_VERSION}-{}.zip",
            found.2
        ),
        size: found.3,
        sha256: found.4.to_owned(),
        binary,
        fonts,
    })
}
