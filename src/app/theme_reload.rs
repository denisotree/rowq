use super::App;
use crate::theme::Theme;
use color_eyre::eyre::{Context, Result};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const INTERVAL: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(super) struct ThemeReload {
    path: Option<PathBuf>,
    checked_at: Option<Instant>,
    source: Option<std::result::Result<String, ErrorKind>>,
    failed: bool,
}

impl ThemeReload {
    fn poll_at(
        &mut self,
        path: Option<&Path>,
        active: &Theme,
        now: Instant,
    ) -> Option<Result<Theme>> {
        let Some(path) = path else {
            *self = Self::default();
            return None;
        };
        if self.path.as_deref() != Some(path) {
            *self = Self {
                path: Some(path.to_owned()),
                ..Self::default()
            };
        } else if self
            .checked_at
            .is_some_and(|last| now.duration_since(last) < INTERVAL)
        {
            return None;
        }
        self.checked_at = Some(now);

        // Compare contents rather than timestamps so rapid edits and atomic saves
        // work even when a replacement file has the same size and modification time.
        let source = std::fs::read_to_string(path);
        let observed = source.as_ref().cloned().map_err(|error| error.kind());
        if self.source.as_ref() == Some(&observed) {
            return None;
        }
        self.source = Some(observed);
        let loaded = source
            .wrap_err_with(|| format!("could not read theme {}", path.display()))
            .and_then(|yaml| {
                Theme::from_yaml(&yaml)
                    .wrap_err_with(|| format!("invalid theme {}", path.display()))
            });
        match loaded {
            Ok(theme) => {
                let recovered = std::mem::take(&mut self.failed);
                (recovered || &theme != active).then_some(Ok(theme))
            }
            Err(error) => {
                self.failed = true;
                Some(Err(error))
            }
        }
    }
}

impl App {
    /// Returns whether the next frame needs to show a changed theme or reload status.
    pub(super) fn poll_theme_reload(&mut self) -> bool {
        let Some(loaded) =
            self.theme_reload
                .poll_at(self.theme_path.as_deref(), &self.theme, Instant::now())
        else {
            return false;
        };
        match loaded {
            Ok(theme) => {
                self.theme = theme;
                self.status_message = format!("Theme reloaded: {}", self.theme.name);
            }
            Err(error) => self.status_message = format!("Theme reload failed: {error:#}"),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Token;
    use crate::types::{Action, AppMode};
    use ratatui::style::Color;

    const TOKYO: &str = include_str!("../../themes/tokyo-night.yaml");

    #[test]
    fn detects_atomic_saves_even_with_unchanged_size_and_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("theme.yaml");
        std::fs::write(&path, TOKYO).unwrap();
        let original_time = std::fs::metadata(&path).unwrap().modified().unwrap();
        let mut active = Theme::load(&path).unwrap();
        let mut reload = ThemeReload::default();
        let now = Instant::now();
        assert!(reload.poll_at(Some(&path), &active, now).is_none());

        let replacement = dir.path().join("replacement.yaml");
        std::fs::write(&replacement, TOKYO.replace("#1A1B26", "#123456")).unwrap();
        std::fs::File::open(&replacement)
            .unwrap()
            .set_modified(original_time)
            .unwrap();
        std::fs::rename(replacement, &path).unwrap();
        // Rapid input must not cause repeated reads before the next check.
        assert!(reload
            .poll_at(Some(&path), &active, now + INTERVAL / 2)
            .is_none());
        active = reload
            .poll_at(Some(&path), &active, now + INTERVAL)
            .unwrap()
            .unwrap();
        assert_eq!(
            active.style(Token::UiBase).bg,
            Some(Color::Rgb(0x12, 0x34, 0x56))
        );
        assert!(reload
            .poll_at(Some(&path), &active, now + INTERVAL * 2)
            .is_none());
    }

    #[test]
    fn reports_errors_once_and_recovers_when_fixed_or_recreated() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("theme.yaml");
        std::fs::write(&path, TOKYO).unwrap();
        let active = Theme::load(&path).unwrap();
        let mut reload = ThemeReload::default();
        let mut now = Instant::now();
        assert!(reload.poll_at(Some(&path), &active, now).is_none());

        for source in [Some("styles: ["), None] {
            match source {
                Some(source) => std::fs::write(&path, source).unwrap(),
                None => std::fs::remove_file(&path).unwrap(),
            }
            now += INTERVAL;
            let error = reload.poll_at(Some(&path), &active, now).unwrap();
            assert!(format!("{:#}", error.unwrap_err()).contains("theme.yaml"));
            now += INTERVAL;
            assert!(reload.poll_at(Some(&path), &active, now).is_none());

            std::fs::write(&path, TOKYO).unwrap();
            now += INTERVAL;
            assert_eq!(
                reload.poll_at(Some(&path), &active, now).unwrap().unwrap(),
                active,
                "recovering to the same theme must clear the error status"
            );
        }
    }

    fn poll(app: &mut App) -> bool {
        // Advance to the next check without making tests sleep.
        app.theme_reload.checked_at = None;
        app.poll_theme_reload()
    }

    #[test]
    fn preview_and_confirmation_reload_without_changing_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tokyo.yaml");
        let config = dir.path().join("config.toml");
        std::fs::write(&path, TOKYO).unwrap();
        std::fs::write(&config, "theme = 'everforest'\n").unwrap();
        let mut app = App::new(Path::new("test_data/sample.csv"), None).unwrap();
        app.themes_dir = Some(dir.path().into());
        app.config_path = Some(config.clone());
        app.handle_action(Action::OpenThemePicker);
        app.handle_action(Action::ThemeNext);
        assert_eq!(app.mode, AppMode::ThemeSelect);
        assert!(!poll(&mut app));

        std::fs::write(&path, TOKYO.replace("#1A1B26", "#123456")).unwrap();
        assert!(poll(&mut app));
        assert_eq!(app.mode, AppMode::ThemeSelect);
        assert_eq!(
            app.theme.style(Token::UiBase).bg,
            Some(Color::Rgb(0x12, 0x34, 0x56))
        );
        app.handle_action(Action::ApplyTheme);
        assert_eq!(app.mode, AppMode::ThemeConfirm);
        let last_valid = app.theme.clone();
        std::fs::write(&path, "styles: [").unwrap();
        assert!(poll(&mut app));
        assert_eq!(app.theme, last_valid);
        assert_eq!(app.mode, AppMode::ThemeConfirm);
        assert!(app.status_message.starts_with("Theme reload failed:"));

        std::fs::write(&path, TOKYO.replace("#1A1B26", "#654321")).unwrap();
        assert!(poll(&mut app));
        assert_eq!(
            app.theme.style(Token::UiBase).bg,
            Some(Color::Rgb(0x65, 0x43, 0x21))
        );
        assert!(app.status_message.starts_with("Theme reloaded:"));
        assert_eq!(app.mode, AppMode::ThemeConfirm);
        assert_eq!(
            std::fs::read_to_string(config).unwrap(),
            "theme = 'everforest'\n"
        );
    }

    #[test]
    fn watches_only_the_active_file_and_resumes_after_cancelling_a_preview() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("theme.yaml");
        std::fs::write(&path, TOKYO).unwrap();
        let mut app = App::new(Path::new("test_data/sample.csv"), None).unwrap();
        app.theme = Theme::load(&path).unwrap();
        app.theme_path = Some(std::fs::canonicalize(&path).unwrap());
        assert!(!poll(&mut app));
        app.handle_action(Action::OpenThemePicker);
        app.handle_action(Action::ThemePrevious);
        assert!(app.theme_path.is_none());
        assert!(!poll(&mut app));
        std::fs::write(&path, TOKYO.replace("#1A1B26", "#123456")).unwrap();
        assert!(!poll(&mut app));
        assert_eq!(app.theme, Theme::default());

        app.handle_action(Action::CancelTheme);
        assert!(poll(&mut app));
        assert_eq!(app.mode, AppMode::Normal);
        assert_eq!(
            app.theme.style(Token::UiBase).bg,
            Some(Color::Rgb(0x12, 0x34, 0x56))
        );
    }
}
