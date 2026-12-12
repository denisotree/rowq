//! Versioned UI token themes. Parse and resolve on load; render with typed styles.

use color_eyre::eyre::{bail, Context, Result};
use ratatui::style::{Color, Modifier, Style};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const EVERFOREST_YAML: &str = include_str!("../themes/everforest.yaml");

macro_rules! tokens {
    ($($variant:ident => ($key:literal, $parent:expr),)*) => {
        /// Supported UI roles. Dotted names are file keys, not runtime lookups.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(usize)]
        pub enum Token { $($variant,)* }
        impl Token {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];
            pub const fn key(self) -> &'static str { match self { $(Self::$variant => $key,)* } }
            pub const fn parent(self) -> Option<Self> { match self { $(Self::$variant => $parent,)* } }
            fn parse(key: &str) -> Result<Self> {
                match key { $($key => Ok(Self::$variant),)* _ => bail!("unknown style token {key:?}") }
            }
        }
    }
}

tokens! {
    UiBase => ("ui.base", None),
    UiText => ("ui.text", None),
    UiMuted => ("ui.text.muted", Some(Self::UiText)),
    UiAccent => ("ui.accent", Some(Self::UiText)),
    UiError => ("ui.error", Some(Self::UiText)),
    UiWarning => ("ui.warning", Some(Self::UiText)),
    UiSuccess => ("ui.success", Some(Self::UiText)),
    UiBorder => ("ui.border", None),
    UiSelection => ("ui.selection", None),
    UiFocus => ("ui.focus", None),
    UiPopup => ("ui.popup", Some(Self::UiBase)),
    UiLoading => ("ui.loading", Some(Self::UiWarning)),
    TableBase => ("table.base", Some(Self::UiBase)),
    TableBorder => ("table.border", Some(Self::UiBorder)),
    TableScrollbar => ("table.scrollbar", Some(Self::UiMuted)),
    TableHeader => ("table.header", Some(Self::TableBase)),
    TableHeaderActive => ("table.header.active", Some(Self::TableHeader)),
    TableHeaderIcon => ("table.header.icon", Some(Self::TableHeader)),
    TableHeaderIconActive => ("table.header.icon.active", Some(Self::TableHeaderActive)),
    TableRow => ("table.row", Some(Self::TableBase)),
    TableRowAlternate => ("table.row.alternate", Some(Self::TableRow)),
    TableRowMarked => ("table.row.marked", Some(Self::UiWarning)),
    TableRowCursor => ("table.row.cursor", Some(Self::UiSelection)),
    TableRowCursorMarked => ("table.row.cursor.marked", Some(Self::TableRowCursor)),
    TableCellCursor => ("table.cell.cursor", Some(Self::TableRowCursor)),
    TableCellCursorMarked => ("table.cell.cursor.marked", Some(Self::TableCellCursor)),
    TableCellNull => ("table.cell.null", Some(Self::UiMuted)),
    TableCellNegative => ("table.cell.negative", Some(Self::UiError)),
    TableFooter => ("table.footer", Some(Self::TableBase)),
    DiffAdded => ("diff.added", Some(Self::UiSuccess)),
    DiffRemoved => ("diff.removed", Some(Self::UiError)),
    DiffChanged => ("diff.changed", Some(Self::UiWarning)),
    DiffCellChanged => ("diff.cell.changed", Some(Self::DiffChanged)),
    DiffCellChangedMarked => ("diff.cell.changed.marked", Some(Self::DiffCellChanged)),
    BrowserDirectory => ("browser.directory", Some(Self::UiAccent)),
    BrowserSupported => ("browser.supported", Some(Self::UiSuccess)),
    BrowserUnsupported => ("browser.unsupported", Some(Self::UiError)),
    StatusBase => ("status.base", Some(Self::UiBase)),
    StatusMode => ("status.mode", Some(Self::UiAccent)),
    StatusMarked => ("status.marked", Some(Self::UiWarning)),
    InputBase => ("input.base", Some(Self::UiPopup)),
    InputBorder => ("input.border", Some(Self::UiBorder)),
    InputPrompt => ("input.prompt", Some(Self::UiWarning)),
    PopupBorder => ("popup.border", Some(Self::UiBorder)),
    PopupHint => ("popup.hint", Some(Self::UiMuted)),
    PopupError => ("popup.error", Some(Self::UiError)),
    ConfirmBorder => ("confirm.border", Some(Self::UiError)),
    ConfirmText => ("confirm.text", Some(Self::UiWarning)),
    ListBase => ("list.base", Some(Self::UiPopup)),
    ListFocus => ("list.focus", Some(Self::UiSelection)),
    ListCursor => ("list.cursor", Some(Self::ListFocus)),
    ListMarked => ("list.marked", Some(Self::UiSuccess)),
    ListContext => ("list.context", Some(Self::UiSuccess)),
    ListConflict => ("list.conflict", Some(Self::UiError)),
    HelpBase => ("help.base", Some(Self::UiPopup)),
    HelpBorder => ("help.border", Some(Self::PopupBorder)),
    HelpHeading => ("help.heading", Some(Self::UiAccent)),
    FormBase => ("form.base", Some(Self::UiPopup)),
    FormBorder => ("form.border", Some(Self::PopupBorder)),
    FormLabel => ("form.label", Some(Self::UiText)),
    FormLabelFocused => ("form.label.focused", Some(Self::UiWarning)),
    FormValue => ("form.value", Some(Self::UiText)),
    FormError => ("form.error", Some(Self::UiError)),
    FormFocus => ("form.focus", Some(Self::UiFocus)),
    FormSeparator => ("form.separator", Some(Self::UiBorder)),
    FormWarning => ("form.warning", Some(Self::UiWarning)),
    FormHint => ("form.hint", Some(Self::PopupHint)),
    SqlBase => ("sql.base", Some(Self::UiPopup)),
    SqlBorder => ("sql.border", Some(Self::UiError)),
    SqlWarning => ("sql.warning", Some(Self::UiError)),
    SqlHint => ("sql.hint", Some(Self::PopupHint)),
    SqlUpdate => ("sql.update", Some(Self::DiffChanged)),
    SqlInsert => ("sql.insert", Some(Self::DiffAdded)),
    SqlDelete => ("sql.delete", Some(Self::DiffRemoved)),
    SqlSchema => ("sql.schema", Some(Self::UiAccent)),
    ChartBase => ("chart.base", Some(Self::UiBase)),
    ChartAxis => ("chart.axis", Some(Self::UiMuted)),
    ChartLine => ("chart.line", Some(Self::UiAccent)),
    ChartCursor => ("chart.cursor", Some(Self::UiWarning)),
    ChartLabel => ("chart.label", Some(Self::UiMuted)),
    ChartLabelCursor => ("chart.label.cursor", Some(Self::UiWarning)),
    ChartValue => ("chart.value", Some(Self::UiText)),
    ChartValueCursor => ("chart.value.cursor", Some(Self::UiWarning)),
    ChartBarValue => ("chart.bar.value", None),
    ChartBarValueCursor => ("chart.bar.value.cursor", Some(Self::ChartBarValue)),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    Dark,
    Light,
}

/// Fully resolved theme. Palette names never reach the rendering layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub variant: Option<Variant>,
    styles: Vec<Style>,
    chart_colors: Vec<Color>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    schema_version: u32,
    name: String,
    #[serde(default, deserialize_with = "present")]
    variant: Option<Variant>,
    #[serde(default)]
    palette: BTreeMap<String, String>,
    styles: BTreeMap<String, StyleDef>,
    #[serde(default)]
    charts: ChartsDef,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChartsDef {
    #[serde(default, deserialize_with = "present")]
    series: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct StyleDef {
    #[serde(default, deserialize_with = "present")]
    fg: Option<String>,
    #[serde(default, deserialize_with = "present")]
    bg: Option<String>,
    // None inherits modifiers; Some([]) explicitly clears them.
    #[serde(default, deserialize_with = "present")]
    modifiers: Option<Vec<TextModifier>>,
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    let value = serde_yaml_ng::Value::deserialize(d)?;
    if value.is_null() {
        return Err(serde::de::Error::custom(
            "invalid type: null; expected a value",
        ));
    }
    T::deserialize(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TextModifier {
    Bold,
    Dim,
    Italic,
    Underline,
    Reversed,
    CrossedOut,
    SlowBlink,
    RapidBlink,
    Hidden,
}

impl TextModifier {
    fn flag(&self) -> Modifier {
        match self {
            Self::Bold => Modifier::BOLD,
            Self::Dim => Modifier::DIM,
            Self::Italic => Modifier::ITALIC,
            Self::Underline => Modifier::UNDERLINED,
            Self::Reversed => Modifier::REVERSED,
            Self::CrossedOut => Modifier::CROSSED_OUT,
            Self::SlowBlink => Modifier::SLOW_BLINK,
            Self::RapidBlink => Modifier::RAPID_BLINK,
            Self::Hidden => Modifier::HIDDEN,
        }
    }
}

impl ThemeFile {
    fn resolve(self) -> Result<Theme> {
        if self.schema_version != 1 {
            bail!(
                "unsupported theme schema_version {}; expected 1",
                self.schema_version
            );
        }
        if self.name.trim().is_empty() {
            bail!("theme name must not be empty");
        }
        let palette: BTreeMap<String, Color> = self
            .palette
            .into_iter()
            .map(|(name, value)| {
                if name.is_empty() || name.contains(['{', '}']) {
                    bail!("invalid palette name {name:?}");
                }
                let color = parse_color(&value).wrap_err_with(|| format!("palette.{name}"))?;
                Ok((name, color))
            })
            .collect::<Result<_>>()?;
        let resolve_color = |value: &str| -> Result<Color> {
            if let Some(name) = value
                .strip_prefix("{palette.")
                .and_then(|s| s.strip_suffix('}'))
            {
                palette
                    .get(name)
                    .copied()
                    .ok_or_else(|| color_eyre::eyre::eyre!("missing palette reference {value:?}"))
            } else if value.starts_with('#') {
                parse_color(value)
            } else if let Some(color) = palette.get(value) {
                Ok(*color)
            } else if value.len() == 6 && value.bytes().all(|c| c.is_ascii_hexdigit()) {
                parse_color(value)
            } else {
                bail!("missing palette reference {value:?}; use a palette name or #RRGGBB")
            }
        };
        let mut definitions: Vec<Option<Style>> = vec![None; Token::ALL.len()];
        for (key, definition) in self.styles {
            let token = Token::parse(&key)?;
            let mut style = Style::default();
            if let Some(fg) = definition.fg {
                style = style.fg(resolve_color(&fg).wrap_err_with(|| format!("styles.{key}.fg"))?);
            }
            if let Some(bg) = definition.bg {
                style = style.bg(resolve_color(&bg).wrap_err_with(|| format!("styles.{key}.bg"))?);
            }
            if let Some(modifiers) = definition.modifiers {
                let flags = modifiers
                    .iter()
                    .fold(Modifier::empty(), |flags, m| flags | m.flag());
                style = style.remove_modifier(Modifier::all()).add_modifier(flags);
            }
            definitions[token as usize] = Some(style);
        }
        let base = definitions[Token::UiBase as usize]
            .ok_or_else(|| color_eyre::eyre::eyre!("styles.ui.base is required, with fg and bg"))?;
        if base.fg.is_none() || base.bg.is_none() {
            bail!("styles.ui.base requires both fg and bg");
        }
        let mut styles = vec![Style::default(); Token::ALL.len()];
        for &token in Token::ALL {
            let fallback = match token {
                Token::UiSelection => Style::default().add_modifier(Modifier::REVERSED),
                _ => token
                    .parent()
                    .map(|parent| styles[parent as usize])
                    .unwrap_or_default(),
            };
            styles[token as usize] =
                fallback.patch(definitions[token as usize].unwrap_or_default());
        }
        let chart_colors = match self.charts.series {
            Some(series) => {
                if series.is_empty() {
                    bail!("charts.series must contain at least one color");
                }
                series
                    .iter()
                    .enumerate()
                    .map(|(i, c)| resolve_color(c).wrap_err_with(|| format!("charts.series[{i}]")))
                    .collect::<Result<_>>()?
            }
            None => vec![styles[Token::UiAccent as usize]
                .fg
                .or(base.fg)
                .expect("base foreground is required")],
        };
        Ok(Theme {
            name: self.name,
            variant: self.variant,
            styles,
            chart_colors,
        })
    }
}

impl Default for Theme {
    fn default() -> Self {
        static DEFAULT: std::sync::OnceLock<Theme> = std::sync::OnceLock::new();
        DEFAULT
            .get_or_init(|| {
                Self::from_yaml(EVERFOREST_YAML).expect("embedded Everforest theme must be valid")
            })
            .clone()
    }
}

impl Theme {
    pub fn load(path: &Path) -> Result<Self> {
        let yaml = std::fs::read_to_string(path)
            .wrap_err_with(|| format!("could not read theme {}", path.display()))?;
        Self::from_yaml(&yaml).wrap_err_with(|| format!("invalid theme {}", path.display()))
    }

    pub fn from_yaml(yaml: &str) -> Result<Self> {
        let value: serde_yaml_ng::Value = serde_yaml_ng::from_str(yaml)?;
        let native = ["schema_version", "styles", "palette"]
            .iter()
            .any(|key| value.get(*key).is_some());
        let file: ThemeFile = if native {
            serde_yaml_ng::from_value(value)?
        } else {
            terminal_theme(value)?
        };
        file.resolve()
    }

    pub fn style(&self, token: Token) -> Style {
        self.styles[token as usize]
    }
    pub fn chart_colors(&self) -> &[Color] {
        &self.chart_colors
    }

    pub fn normal_row_style(&self, index: usize) -> Style {
        self.style(if index.is_multiple_of(2) {
            Token::TableRow
        } else {
            Token::TableRowAlternate
        })
    }

    /// Content/diff patches come first. These state patches have the final say.
    pub fn row_state_style(&self, marked: bool, cursor: bool) -> Style {
        let mut style = Style::default();
        if marked {
            style = style.patch(self.style(Token::TableRowMarked));
        }
        if cursor {
            style = style.patch(self.style(if marked {
                Token::TableRowCursorMarked
            } else {
                Token::TableRowCursor
            }));
        }
        style
    }

    pub fn cell_state_style(&self, marked: bool, cursor_row: bool, cursor_col: bool) -> Style {
        let mut style = self.row_state_style(marked, cursor_row);
        if cursor_row && cursor_col {
            style = style.patch(self.style(if marked {
                Token::TableCellCursorMarked
            } else {
                Token::TableCellCursor
            }));
        }
        style
    }
}

fn parse_color(hex: &str) -> Result<Color> {
    let digits = hex.strip_prefix('#').unwrap_or(hex);
    if digits.len() != 6 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        bail!("invalid color {hex:?}: expected #RRGGBB or a {{palette.name}} reference");
    }
    let rgb = u32::from_str_radix(digits, 16)?;
    Ok(Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
}

/// Import a terminal palette using the embedded role mapping, replacing every
/// palette entry so none of Everforest's colors leak into the imported theme.
fn terminal_theme(value: serde_yaml_ng::Value) -> Result<ThemeFile> {
    let map = value
        .as_mapping()
        .ok_or_else(|| color_eyre::eyre::eyre!("expected a YAML theme mapping"))?;
    let color = |key: &str| -> Result<Color> {
        let hex = map
            .get(serde_yaml_ng::Value::String(key.into()))
            .and_then(|v| v.as_str())
            .ok_or_else(|| color_eyre::eyre::eyre!("missing color {key}"))?;
        parse_color(hex).wrap_err_with(|| format!("invalid {key}"))
    };
    let mut file: ThemeFile = serde_yaml_ng::from_str(EVERFOREST_YAML)?;
    file.name = map
        .get(serde_yaml_ng::Value::String("name".into()))
        .and_then(|v| v.as_str())
        .ok_or_else(|| color_eyre::eyre::eyre!("missing theme name"))?
        .into();
    file.variant = map
        .get(serde_yaml_ng::Value::String("variant".into()))
        .cloned()
        .map(serde_yaml_ng::from_value)
        .transpose()?;
    let ansi: Vec<Color> = (1..=16)
        .map(|i| color(&format!("color_{i:02}")))
        .collect::<Result<_>>()?;
    for key in ["cursor", "cursor_text", "selection", "selection_text"] {
        if map.contains_key(serde_yaml_ng::Value::String(key.into())) {
            color(key)?;
        }
    }
    let bg = color("background")?;
    let fg = color("foreground")?;
    file.palette = [
        ("bg_dim", mix(bg, Color::Rgb(0, 0, 0), 8)),
        ("bg0", bg),
        ("bg1", mix(bg, fg, 5)),
        ("bg2", mix(bg, fg, 10)),
        ("bg3", mix(bg, fg, 15)),
        ("bg4", mix(bg, fg, 20)),
        ("fg", fg),
        ("red", ansi[1]),
        ("orange", mix(ansi[1], ansi[3], 50)),
        ("yellow", ansi[3]),
        ("green", ansi[2]),
        ("aqua", ansi[6]),
        ("blue", ansi[4]),
        ("purple", ansi[5]),
        ("grey0", mix(bg, fg, 45)),
        ("grey1", mix(bg, fg, 60)),
        ("grey2", mix(bg, fg, 75)),
    ]
    .into_iter()
    .map(|(key, color)| {
        let Color::Rgb(r, g, b) = color else {
            unreachable!("imported colors are RGB");
        };
        (key.into(), format!("#{r:02X}{g:02X}{b:02X}"))
    })
    .collect();
    Ok(file)
}

fn mix(a: Color, b: Color, percent: u32) -> Color {
    let (Color::Rgb(ar, ag, ab), Color::Rgb(br, bg, bb)) = (a, b) else {
        unreachable!("loaded colors are RGB")
    };
    let channel = |a: u8, b: u8| ((a as u32 * (100 - percent) + b as u32 * percent) / 100) as u8;
    Color::Rgb(channel(ar, br), channel(ag, bg), channel(ab, bb))
}

#[derive(Debug)]
pub struct ThemeChoice {
    pub label: String,
    pub path: Option<PathBuf>,
}

pub struct ThemePicker {
    pub choices: Vec<ThemeChoice>,
    pub index: usize,
    pub previous_theme: Theme,
    pub previous_path: Option<PathBuf>,
    pub previous_status: String,
    pub save_error: Option<String>,
}

impl ThemePicker {
    pub fn new(
        theme: &Theme,
        current: Option<&Path>,
        directory: Option<&Path>,
        sources: &[PathBuf],
        status: &str,
    ) -> Result<Self> {
        let mut paths = Vec::new();
        if let Some(directory) = directory {
            match std::fs::read_dir(directory) {
                Ok(entries) => {
                    for entry in entries {
                        let path = entry?.path();
                        let yaml = path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                            s.eq_ignore_ascii_case("yaml") || s.eq_ignore_ascii_case("yml")
                        });
                        if path.is_file() && yaml {
                            paths.push(std::fs::canonicalize(path)?);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(e).wrap_err_with(|| {
                        format!("could not list themes in {}", directory.display())
                    })
                }
            }
        }
        for source in sources {
            if source.is_file() {
                paths.push(std::fs::canonicalize(source)?);
            }
        }
        if let Some(current) = current {
            let current = std::fs::canonicalize(current).unwrap_or_else(|_| current.to_owned());
            if !paths.contains(&current) {
                paths.push(current);
            }
        }
        paths.sort();
        paths.dedup();
        let mut choices = vec![ThemeChoice {
            label: "Everforest (built in)".into(),
            path: None,
        }];
        choices.extend(paths.into_iter().map(|path| {
            ThemeChoice {
                label: path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                path: Some(path),
            }
        }));
        let index = choices
            .iter()
            .position(|c| c.path.as_deref() == current)
            .unwrap_or(0);
        Ok(Self {
            choices,
            index,
            previous_theme: theme.clone(),
            previous_path: current.map(Path::to_owned),
            previous_status: status.into(),
            save_error: None,
        })
    }
}
