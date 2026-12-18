use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ThemeColors {
    pub primary: String,
    pub primary_deep: String,
    pub accent: String,
    pub accent_on_primary: String,
    pub surface: String,
    pub text: String,
    pub text_strong: String,
    pub field: String,
    pub muted: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PalettePreset {
    pub key: &'static str,
    pub label: &'static str,
    pub colors: ThemeColorsJson,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ThemeColorsJson {
    pub primary: &'static str,
    pub primary_deep: &'static str,
    pub accent: &'static str,
    pub accent_on_primary: &'static str,
    pub surface: &'static str,
    pub text: &'static str,
    pub text_strong: &'static str,
    pub field: &'static str,
    pub muted: &'static str,
}

impl From<&ThemeColorsJson> for ThemeColors {
    fn from(colors: &ThemeColorsJson) -> Self {
        Self {
            primary: colors.primary.to_owned(),
            primary_deep: colors.primary_deep.to_owned(),
            accent: colors.accent.to_owned(),
            accent_on_primary: colors.accent_on_primary.to_owned(),
            surface: colors.surface.to_owned(),
            text: colors.text.to_owned(),
            text_strong: colors.text_strong.to_owned(),
            field: colors.field.to_owned(),
            muted: colors.muted.to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FontPairPreset {
    pub key: &'static str,
    pub label: &'static str,
    pub display: &'static str,
    pub body: &'static str,
}

pub const DEFAULT_PALETTE_KEY: &str = "default";
pub const CUSTOM_PALETTE_KEY: &str = "custom";
pub const DEFAULT_FONT_PAIR_KEY: &str = "dm_serif_dm_sans";

pub const PALETTE_PRESETS: &[PalettePreset] = &[
    PalettePreset {
        key: "default",
        label: "Clássico (Marinho & Dourado)",
        colors: ThemeColorsJson {
            primary: "#1e2e45",
            primary_deep: "#172435",
            accent: "#9a9162",
            accent_on_primary: "#9e9566",
            surface: "#e8e9e1",
            text: "#3a3a38",
            text_strong: "#1a1a1a",
            field: "#022a3a",
            muted: "#777777",
        },
    },
    PalettePreset {
        key: "forest_ochre",
        label: "Verde Musgo & Ocre",
        colors: ThemeColorsJson {
            primary: "#1a332a",
            primary_deep: "#12241d",
            accent: "#9e7c38",
            accent_on_primary: "#b89958",
            surface: "#f2f2ec",
            text: "#2f3330",
            text_strong: "#141715",
            field: "#152922",
            muted: "#5f6660",
        },
    },
    PalettePreset {
        key: "burgundy_ivory",
        label: "Bordô & Marfim",
        colors: ThemeColorsJson {
            primary: "#421c24",
            primary_deep: "#2e1218",
            accent: "#a37c36",
            accent_on_primary: "#c49f5e",
            surface: "#f7f4ef",
            text: "#362e30",
            text_strong: "#1a1415",
            field: "#36171d",
            muted: "#695f61",
        },
    },
    PalettePreset {
        key: "charcoal_sage",
        label: "Grafite & Sálvia",
        colors: ThemeColorsJson {
            primary: "#222629",
            primary_deep: "#16191b",
            accent: "#6d9178",
            accent_on_primary: "#8aad97",
            surface: "#f0f2ef",
            text: "#2e3330",
            text_strong: "#141715",
            field: "#1c211e",
            muted: "#5c635f",
        },
    },
];

pub const FONT_PAIR_PRESETS: &[FontPairPreset] = &[
    FontPairPreset {
        key: "dm_serif_dm_sans",
        label: "DM Serif Display & DM Sans (Padrão)",
        display: "'DM Serif Display', ui-serif, Georgia, serif",
        body: "'DM Sans', ui-sans-serif, system-ui, sans-serif",
    },
    FontPairPreset {
        key: "instrument",
        label: "Instrument Serif & Instrument Sans",
        display: "'Instrument Serif', ui-serif, Georgia, serif",
        body: "'Instrument Sans', ui-sans-serif, system-ui, sans-serif",
    },
    FontPairPreset {
        key: "playfair_source_sans",
        label: "Playfair Display & Source Sans 3",
        display: "'Playfair Display', ui-serif, Georgia, serif",
        body: "'Source Sans 3', ui-sans-serif, system-ui, sans-serif",
    },
    FontPairPreset {
        key: "cormorant_inter",
        label: "Cormorant Garamond & Inter",
        display: "'Cormorant Garamond', ui-serif, Georgia, serif",
        body: "'Inter', ui-sans-serif, system-ui, sans-serif",
    },
];

pub fn find_palette(key: &str) -> Option<&'static PalettePreset> {
    PALETTE_PRESETS.iter().find(|p| p.key == key)
}

pub fn find_font_pair(key: &str) -> Option<&'static FontPairPreset> {
    FONT_PAIR_PRESETS.iter().find(|f| f.key == key)
}
