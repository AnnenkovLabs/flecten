//! Theme ids and their colors.

use crate::str_enum;

str_enum!(
    #[derive(Default)]
    ThemeId { #[default] Default = "default", Minimalism = "minimalism", ObsidianPrism = "obsidian-prism", Flexure = "flexure" }
);
str_enum!(ThemeColorSlot { Primary = "primary", Bg = "bg", Surface = "surface", Sidebar = "sidebar", Text = "text" });

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeColorPreset {
    pub id: &'static str,
    pub colors: &'static [(ThemeColorSlot, &'static str)],
    pub preview: [&'static str; 3],
}

/// The built-in colors of a theme, one per slot in slot order.
pub fn theme_default_colors(theme: ThemeId) -> &'static [(ThemeColorSlot, &'static str)] {
    match theme {
        ThemeId::Default => &[
            (ThemeColorSlot::Primary, "#b7a1e8"),
            (ThemeColorSlot::Bg, "#171717"),
            (ThemeColorSlot::Surface, "#1b1b1b"),
            (ThemeColorSlot::Sidebar, "#0e0e0e"),
            (ThemeColorSlot::Text, "#f0efed"),
        ],
        ThemeId::Minimalism => &[
            (ThemeColorSlot::Primary, "#f0f0f0"),
            (ThemeColorSlot::Bg, "#181818"),
            (ThemeColorSlot::Surface, "#1f1f1f"),
            (ThemeColorSlot::Sidebar, "#141414"),
            (ThemeColorSlot::Text, "#f0f0f0"),
        ],
        ThemeId::ObsidianPrism => &[
            (ThemeColorSlot::Primary, "#669df6"),
            (ThemeColorSlot::Bg, "#0e0f14"),
            (ThemeColorSlot::Surface, "#13151d"),
            (ThemeColorSlot::Sidebar, "#08090d"),
            (ThemeColorSlot::Text, "#f2f3f7"),
        ],
        ThemeId::Flexure => &[
            (ThemeColorSlot::Primary, "#b7a1e8"),
            (ThemeColorSlot::Bg, "#121217"),
            (ThemeColorSlot::Surface, "#1a1a20"),
            (ThemeColorSlot::Sidebar, "#060608"),
            (ThemeColorSlot::Text, "#f1eff4"),
        ],
    }
}

/// The colors offered for one slot.
pub fn theme_color_swatches(slot: ThemeColorSlot) -> &'static [&'static str] {
    match slot {
        ThemeColorSlot::Primary => &[
            "#b7a1e8", "#669df6", "#65c8d8", "#52c48c", "#9cd175", "#e8b366", "#e89566", "#e88da8",
            "#e6e6e6", "#6355d9",
        ],
        ThemeColorSlot::Bg => &[
            "#171717", "#181818", "#0e0f14", "#111614", "#171512", "#171215", "#101518", "#0b0b0c",
            "#f7f7f5", "#f2f4f8",
        ],
        ThemeColorSlot::Surface => &[
            "#1b1b1b", "#1e1e1e", "#13151d", "#171d1a", "#1f1c18", "#1f181c", "#161d21", "#232326",
            "#ffffff", "#f8f9fc",
        ],
        ThemeColorSlot::Sidebar => &[
            "#0e0e0e", "#141414", "#08090d", "#0b0f0d", "#100f0d", "#100c0e", "#0a0e10", "#050506",
            "#efeeeb", "#e8ebf2",
        ],
        ThemeColorSlot::Text => &[
            "#f0efed", "#ececec", "#f2f3f7", "#eef3f0", "#f2eee8", "#f3edf0", "#edf3f5", "#ffffff",
            "#18181b", "#1f2430",
        ],
    }
}

pub const THEME_COLOR_PRESETS: &[ThemeColorPreset] = &[
    ThemeColorPreset {
        id: "iris",
        colors: &[
            (ThemeColorSlot::Primary, "#b7a1e8"),
            (ThemeColorSlot::Bg, "#171717"),
            (ThemeColorSlot::Surface, "#1b1b1b"),
            (ThemeColorSlot::Sidebar, "#0e0e0e"),
            (ThemeColorSlot::Text, "#f0efed"),
        ],
        preview: ["#171717", "#1b1b1b", "#b7a1e8"],
    },
    ThemeColorPreset {
        id: "cobalt",
        colors: &[
            (ThemeColorSlot::Primary, "#669df6"),
            (ThemeColorSlot::Bg, "#0e0f14"),
            (ThemeColorSlot::Surface, "#13151d"),
            (ThemeColorSlot::Sidebar, "#08090d"),
            (ThemeColorSlot::Text, "#f2f3f7"),
        ],
        preview: ["#0e0f14", "#13151d", "#669df6"],
    },
    ThemeColorPreset {
        id: "emerald",
        colors: &[
            (ThemeColorSlot::Primary, "#52c48c"),
            (ThemeColorSlot::Bg, "#111614"),
            (ThemeColorSlot::Surface, "#171d1a"),
            (ThemeColorSlot::Sidebar, "#0b0f0d"),
            (ThemeColorSlot::Text, "#eef3f0"),
        ],
        preview: ["#111614", "#171d1a", "#52c48c"],
    },
    ThemeColorPreset {
        id: "amber",
        colors: &[
            (ThemeColorSlot::Primary, "#e8b366"),
            (ThemeColorSlot::Bg, "#171512"),
            (ThemeColorSlot::Surface, "#1f1c18"),
            (ThemeColorSlot::Sidebar, "#100f0d"),
            (ThemeColorSlot::Text, "#f2eee8"),
        ],
        preview: ["#171512", "#1f1c18", "#e8b366"],
    },
    ThemeColorPreset {
        id: "rose",
        colors: &[
            (ThemeColorSlot::Primary, "#e88da8"),
            (ThemeColorSlot::Bg, "#171215"),
            (ThemeColorSlot::Surface, "#1f181c"),
            (ThemeColorSlot::Sidebar, "#100c0e"),
            (ThemeColorSlot::Text, "#f3edf0"),
        ],
        preview: ["#171215", "#1f181c", "#e88da8"],
    },
    ThemeColorPreset {
        id: "cyan",
        colors: &[
            (ThemeColorSlot::Primary, "#65c8d8"),
            (ThemeColorSlot::Bg, "#101518"),
            (ThemeColorSlot::Surface, "#161d21"),
            (ThemeColorSlot::Sidebar, "#0a0e10"),
            (ThemeColorSlot::Text, "#edf3f5"),
        ],
        preview: ["#101518", "#161d21", "#65c8d8"],
    },
    ThemeColorPreset {
        id: "monochrome",
        colors: &[
            (ThemeColorSlot::Primary, "#e6e6e6"),
            (ThemeColorSlot::Bg, "#161616"),
            (ThemeColorSlot::Surface, "#1d1d1d"),
            (ThemeColorSlot::Sidebar, "#101010"),
            (ThemeColorSlot::Text, "#f0f0f0"),
        ],
        preview: ["#161616", "#1d1d1d", "#e6e6e6"],
    },
    ThemeColorPreset {
        id: "dark",
        colors: &[
            (ThemeColorSlot::Primary, "#346bf1"),
            (ThemeColorSlot::Bg, "#000000"),
            (ThemeColorSlot::Surface, "#111111"),
            (ThemeColorSlot::Sidebar, "#000000"),
            (ThemeColorSlot::Text, "#f5f5f5"),
        ],
        preview: ["#000000", "#111111", "#346bf1"],
    },
    ThemeColorPreset {
        id: "daylight",
        colors: &[
            (ThemeColorSlot::Primary, "#6355d9"),
            (ThemeColorSlot::Bg, "#f7f7f5"),
            (ThemeColorSlot::Surface, "#ffffff"),
            (ThemeColorSlot::Sidebar, "#efeeeb"),
            (ThemeColorSlot::Text, "#18181b"),
        ],
        preview: ["#f7f7f5", "#ffffff", "#6355d9"],
    },
];
