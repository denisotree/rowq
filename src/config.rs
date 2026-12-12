//! Application appearance settings. No config file is required.

use crate::theme::Theme;
use color_eyre::eyre::{bail, Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct Appearance {
    pub theme: Theme,
    pub theme_path: Option<PathBuf>,
    pub themes_dir: Option<PathBuf>,
    pub config_path: Option<PathBuf>,
}

/// Use XDG conventions on Unix, including macOS, and APPDATA on Windows.
pub fn config_path() -> Option<PathBuf> {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    #[cfg(windows)]
    let root = root.or_else(|| std::env::var_os("APPDATA").map(PathBuf::from));
    #[cfg(not(windows))]
    let root =
        root.or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    root.map(|root| root.join("rowq/config.toml"))
}

pub fn load(cli_theme: Option<&str>, explicit_config: Option<&Path>) -> Result<Appearance> {
    let default_path = config_path();
    let path = explicit_config.or(default_path.as_deref());
    let env_theme = std::env::var("ROWQ_THEME").ok();
    load_at(
        path,
        cli_theme.or(env_theme.as_deref()),
        explicit_config.is_some(),
    )
}

/// Explicit selections are relative to the working directory; config selections
/// are relative to the config file. Bare names also search its themes directory.
pub fn load_at(
    config: Option<&Path>,
    selection: Option<&str>,
    required: bool,
) -> Result<Appearance> {
    let parent = config.and_then(Path::parent);
    let themes_dir = parent.map(|p| p.join("themes"));
    let configured = match config {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => {
                let doc = text
                    .parse::<toml_edit::DocumentMut>()
                    .wrap_err_with(|| format!("invalid config {}", path.display()))?;
                match doc.get("theme") {
                    Some(value) => Some(
                        value
                            .as_str()
                            .ok_or_else(|| {
                                color_eyre::eyre::eyre!(
                                    "theme in {} must be a string",
                                    path.display()
                                )
                            })?
                            .to_owned(),
                    ),
                    None => None,
                }
            }
            Err(e) if !required && e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                return Err(e).wrap_err_with(|| format!("could not read config {}", path.display()))
            }
        },
        None => None,
    };
    let selected = selection.or(configured.as_deref()).unwrap_or("everforest");
    let theme_path = if selected == "everforest" {
        None
    } else {
        if selected.trim().is_empty() {
            bail!("theme must be a file path, a theme name, or everforest");
        }
        let requested = Path::new(selected);
        let direct = if selection.is_none() && !requested.is_absolute() {
            parent.unwrap_or_else(|| Path::new(".")).join(requested)
        } else {
            requested.to_path_buf()
        };
        let path = if direct.is_file() || requested.components().count() != 1 {
            direct
        } else {
            themes_dir
                .as_ref()
                .and_then(|dir| {
                    [
                        dir.join(requested),
                        dir.join(format!("{selected}.yaml")),
                        dir.join(format!("{selected}.yml")),
                    ]
                    .into_iter()
                    .find(|p| p.is_file())
                })
                .unwrap_or(direct)
        };
        Some(
            std::fs::canonicalize(&path)
                .wrap_err_with(|| format!("could not find theme {}", path.display()))?,
        )
    };
    let theme = match theme_path.as_deref() {
        Some(path) => Theme::load(path)?,
        None => Theme::default(),
    };
    Ok(Appearance {
        theme,
        theme_path,
        themes_dir,
        config_path: config.map(Path::to_owned),
    })
}

/// Update only the theme preference. Write beside the destination and rename it
/// into place so a failed write cannot truncate the existing configuration.
pub fn save_theme(config: &Path, theme: Option<&Path>) -> Result<()> {
    let selection = match theme {
        Some(path) => std::fs::canonicalize(path)
            .wrap_err_with(|| format!("could not find theme {}", path.display()))?
            .to_str()
            .ok_or_else(|| color_eyre::eyre::eyre!("theme path must be valid UTF-8"))?
            .to_owned(),
        None => "everforest".into(),
    };
    // Follow a dotfiles symlink rather than replacing the link itself.
    let destination = match std::fs::symlink_metadata(config) {
        Ok(meta) if meta.file_type().is_symlink() => std::fs::canonicalize(config)
            .wrap_err_with(|| format!("could not resolve config {}", config.display()))?,
        Ok(_) => config.to_owned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => config.to_owned(),
        Err(e) => {
            return Err(e)
                .wrap_err_with(|| format!("could not inspect config {}", config.display()))
        }
    };
    let text = match std::fs::read_to_string(&destination) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(e).wrap_err_with(|| format!("could not read config {}", config.display()))
        }
    };
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .wrap_err_with(|| format!("invalid config {}", config.display()))?;
    if let Some(item) = doc.get_mut("theme") {
        if !item.is_str() {
            bail!("theme in {} must be a string", config.display());
        }
        let value = item.as_value_mut().expect("a string is a value");
        let mut updated = toml_edit::Value::from(selection);
        *updated.decor_mut() = value.decor().clone();
        *value = updated;
    } else {
        doc["theme"] = toml_edit::value(selection);
    }
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .wrap_err_with(|| format!("could not create config directory {}", parent.display()))?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)
        .wrap_err_with(|| format!("could not write config {}", config.display()))?;
    if let Ok(metadata) = std::fs::metadata(&destination) {
        pending.as_file().set_permissions(metadata.permissions())?;
    }
    pending
        .write_all(doc.to_string().as_bytes())
        .wrap_err_with(|| format!("could not write config {}", config.display()))?;
    pending.as_file().sync_all()?;
    pending
        .persist(&destination)
        .wrap_err_with(|| format!("could not save config {}", config.display()))?;
    Ok(())
}
