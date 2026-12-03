// SPDX-License-Identifier: AGPL-3.0-or-later
//! JSON theme definitions resolve into a palette shared by the desktop UI thread.
use serde::Deserialize;
use std::{cell::RefCell, collections::BTreeMap, io::Read, path::Path, sync::LazyLock};

#[derive(Clone, Copy, Debug, Deserialize, Ord, PartialOrd, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum ThemeColor {
    Background,
    Panel,
    Rail,
    Surface,
    Border,
    ControlBorder,
    Hover,
    Selected,
    Accent,
    AccentFill,
    AccentInk,
    Text,
    Muted,
    Danger,
    DangerBackground,
    Warning,
    WarningBackground,
    Success,
    SuccessBackground,
    MentionBackground,
    MentionBorder,
    CodeBackground,
    CodeText,
    Focus,
}

const COLOR_COUNT: usize = ThemeColor::Focus as usize + 1;
const MAX_THEME_BYTES: u64 = 64 * 1024;

#[derive(Clone)]
pub(super) struct Theme {
    pub id: String,
    pub name: String,
    palette: [u32; COLOR_COUNT],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    schema_version: u32,
    id: String,
    name: String,
    extends: Option<String>,
    colors: BTreeMap<ThemeColor, HexColor>,
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct HexColor(u32);

impl TryFrom<String> for HexColor {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let digits = value
            .strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or("Colors must use #RRGGBB hex notation")?;
        u32::from_str_radix(digits, 16)
            .map(Self)
            .map_err(|_| "Invalid color")
    }
}

impl Definition {
    fn resolve(self, parent: Option<&Theme>) -> Result<Theme, String> {
        if self.schema_version != 1 {
            return Err(format!(
                "Unsupported theme schema version {}.",
                self.schema_version
            ));
        }
        let valid_id = self.id.len() <= 80
            && self
                .id
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_lowercase())
            && self.id.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
            });
        if !valid_id {
            return Err("Theme IDs must start with a lowercase letter and use lowercase letters, digits, dots, underscores, or hyphens.".into());
        }
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return Err("Theme names must contain 1 to 64 printable characters.".into());
        }
        if parent.is_none() && self.colors.len() != COLOR_COUNT {
            return Err("A base palette must define every color.".into());
        }
        let mut palette = parent.map_or([0; COLOR_COUNT], |theme| theme.palette);
        for (role, color) in self.colors {
            palette[role as usize] = color.0;
        }
        Ok(Theme {
            id: self.id,
            name: name.to_owned(),
            palette,
        })
    }
}

static BUILTINS: LazyLock<[Theme; 2]> = LazyLock::new(|| {
    let dark: Definition = serde_json::from_str(include_str!("../assets/themes/dark.json"))
        .expect("bundled Dark JSON is valid");
    let dark = dark
        .resolve(None)
        .expect("bundled Dark defines every color");
    let coal: Definition = serde_json::from_str(include_str!("../assets/themes/coal.json"))
        .expect("bundled Coal JSON is valid");
    let coal = coal.resolve(Some(&dark)).expect("bundled Coal is valid");
    [dark, coal]
});

struct ActivePalette {
    colors: [u32; COLOR_COUNT],
    revision: u64,
}

thread_local! {
    // GPUI renders on its UI thread. A device-wide palette also covers independent views and overlays.
    static ACTIVE: RefCell<ActivePalette> = RefCell::new(ActivePalette {
        colors: builtins()[0].palette,
        revision: 0,
    });
}

pub(super) fn builtins() -> &'static [Theme] {
    &*BUILTINS
}

pub(super) fn parse_import(value: &serde_json::Value) -> Result<Theme, String> {
    let definition =
        Definition::deserialize(value).map_err(|error| format!("Invalid theme: {error}."))?;
    if builtins().iter().any(|theme| theme.id == definition.id) {
        return Err("This ID belongs to a built-in theme. Choose a different ID.".into());
    }
    let base_id = definition.extends.as_deref().unwrap_or("dark");
    let base = builtins()
        .iter()
        .find(|theme| theme.id == base_id)
        .ok_or("Themes can extend Dark or Coal. Use `dark` or `coal` in the extends field.")?;
    definition.resolve(Some(base))
}

pub(super) fn read_import(path: &Path) -> Result<serde_json::Value, String> {
    let info = path
        .metadata()
        .map_err(|error| format!("Could not open theme: {error}."))?;
    if !info.is_file() {
        return Err("Choose a theme JSON file.".into());
    }
    let file =
        std::fs::File::open(path).map_err(|error| format!("Could not open theme: {error}."))?;
    let mut data = Vec::new();
    file.take(MAX_THEME_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|error| format!("Could not read theme: {error}."))?;
    if data.len() as u64 > MAX_THEME_BYTES {
        return Err("Theme files must be 64 KiB or smaller.".into());
    }
    serde_json::from_slice(&data).map_err(|error| format!("Invalid theme JSON: {error}."))
}

pub(super) fn apply(theme: &Theme) {
    ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        if active.colors != theme.palette {
            active.colors = theme.palette;
            active.revision = active.revision.wrapping_add(1);
        }
    });
}

pub(super) fn revision() -> u64 {
    ACTIVE.with(|active| active.borrow().revision)
}

pub(super) fn theme_value(role: ThemeColor) -> u32 {
    ACTIVE.with(|active| active.borrow().colors[role as usize])
}

pub(super) fn theme_color(role: ThemeColor) -> gpui::Rgba {
    gpui::rgb(theme_value(role))
}

pub(super) fn theme_alpha(role: ThemeColor, alpha: f32) -> gpui::Rgba {
    gpui::Rgba {
        a: alpha,
        ..theme_color(role)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_palettes_inherit_and_switch_on_the_ui_thread() {
        let theme = parse_import(&serde_json::json!({
            "schema_version": 1, "id": "example.sample", "name": "Example", "extends": "coal",
            "colors": {"accent": "#987654"}
        }))
        .unwrap();
        let initial_revision = revision();
        apply(&theme);
        let imported_revision = revision();
        assert_ne!(imported_revision, initial_revision);
        apply(&theme);
        assert_eq!(revision(), imported_revision);
        assert_eq!(theme_value(ThemeColor::Background), 0x000000);
        assert_eq!(theme_value(ThemeColor::Accent), 0x987654);
        apply(&builtins()[0]);
        assert_eq!(theme_value(ThemeColor::Background), 0x1c2024);
    }

    #[test]
    fn rejects_unsupported_and_malformed_theme_files() {
        for content in [
            r#"{"schema_version":2,"id":"example","name":"Example","colors":{}}"#,
            r#"{"schema_version":1,"id":"dark","name":"Example","colors":{}}"#,
            r#"{"schema_version":1,"id":"example","name":"Example","extends":"example","colors":{}}"#,
            r#"{"schema_version":1,"id":"example","name":"Example","colors":{"accent":"blue"}}"#,
            r##"{"schema_version":1,"id":"example","name":"Example","colors":{"unknown":"#123456"}}"##,
        ] {
            assert!(
                parse_import(&serde_json::from_str(content).unwrap()).is_err(),
                "{content}"
            );
        }
    }

    #[test]
    fn both_distributed_examples_can_be_imported() {
        for (content, id) in [
            (
                include_str!("../../../examples/themes/light.json"),
                "examples.light",
            ),
            (
                include_str!("../../../examples/themes/blurple.json"),
                "examples.blurple",
            ),
        ] {
            let source = serde_json::from_str(content).unwrap();
            let theme = parse_import(&source).unwrap();
            assert_eq!(theme.id, id);
        }
    }
}
