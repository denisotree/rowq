use crate::app::App;
use crate::theme::{Theme, ThemePicker};
use crate::types::{Action, AppMode};

impl App {
    pub(in crate::app) fn handle_theme_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::OpenThemePicker => {
                self.mode = AppMode::Normal;
                if let Some(path) = &self.theme_path {
                    let source = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
                    if !self.theme_sources.contains(&source) {
                        self.theme_sources.push(source);
                    }
                }
                match ThemePicker::new(
                    &self.theme,
                    self.theme_path.as_deref(),
                    self.themes_dir.as_deref(),
                    &self.theme_sources,
                    &self.status_message,
                ) {
                    Ok(picker) => {
                        let only_default = picker.choices.len() == 1;
                        self.theme_picker = Some(picker);
                        self.mode = AppMode::ThemeSelect;
                        self.status_message = if only_default {
                            match &self.themes_dir {
                                Some(dir) => {
                                    format!("Add YAML themes to {} and reopen zt", dir.display())
                                }
                                None => {
                                    "Use --theme <path> to preview an external YAML theme".into()
                                }
                            }
                        } else {
                            "Enter chooses; Esc restores".into()
                        };
                    }
                    Err(e) => self.status_message = format!("{e:#}"),
                }
            }
            Action::ThemeNext | Action::ThemePrevious => {
                if let Some(picker) = &mut self.theme_picker {
                    let count = picker.choices.len();
                    picker.index = if matches!(action, Action::ThemeNext) {
                        (picker.index + 1) % count
                    } else {
                        (picker.index + count - 1) % count
                    };
                    self.preview_theme();
                }
            }
            Action::ApplyTheme => {
                if self.theme_picker.is_some() {
                    if self.mode == AppMode::ThemeConfirm {
                        self.theme_picker = None;
                        self.mode = AppMode::Normal;
                        self.status_message = format!("Theme: {} (session only)", self.theme.name);
                    } else if self.preview_theme() {
                        self.mode = AppMode::ThemeConfirm;
                        self.theme_picker.as_mut().unwrap().save_error = None;
                        self.status_message = "Save as default?".into();
                    }
                }
            }
            Action::SaveThemePreference => {
                if self.mode == AppMode::ThemeConfirm
                    && self.theme_picker.is_some()
                    && self.preview_theme()
                {
                    let saved = match self.config_path.as_deref() {
                        Some(path) => crate::config::save_theme(path, self.theme_path.as_deref()),
                        None => Err(color_eyre::eyre::eyre!(
                            "could not determine the config file location"
                        )),
                    };
                    match saved {
                        Ok(()) => {
                            self.theme_picker = None;
                            self.mode = AppMode::Normal;
                            self.status_message =
                                format!("Default theme saved: {}", self.theme.name);
                        }
                        Err(error) => {
                            self.theme_picker.as_mut().unwrap().save_error =
                                Some(format!("{error:#}"));
                            self.status_message =
                                "Could not save theme. Press n for this session or Esc to go back"
                                    .into();
                        }
                    }
                }
            }
            Action::BackToThemePicker => {
                if let Some(picker) = &mut self.theme_picker {
                    picker.save_error = None;
                    self.mode = AppMode::ThemeSelect;
                    self.status_message =
                        format!("Preview: {}. Enter chooses, Esc restores", self.theme.name);
                }
            }
            Action::CancelTheme => {
                if let Some(picker) = self.theme_picker.take() {
                    self.theme = picker.previous_theme;
                    self.theme_path = picker.previous_path;
                    self.status_message = picker.previous_status;
                    self.mode = AppMode::Normal;
                }
            }
            _ => return Some(action),
        }
        None
    }

    fn preview_theme(&mut self) -> bool {
        let Some(picker) = &self.theme_picker else {
            return false;
        };
        let choice = &picker.choices[picker.index];
        let loaded = match choice.path.as_deref() {
            Some(path) => Theme::load(path),
            None => Ok(Theme::default()),
        };
        match loaded {
            Ok(theme) => {
                self.theme = theme;
                self.theme_path = choice.path.clone();
                self.status_message =
                    format!("Preview: {}. Enter chooses, Esc restores", self.theme.name);
                true
            }
            Err(e) => {
                let message = format!("{e:#}");
                if self.mode == AppMode::ThemeConfirm {
                    if let Some(picker) = &mut self.theme_picker {
                        picker.save_error = Some(message.clone());
                    }
                }
                self.status_message = message;
                false
            }
        }
    }
}
