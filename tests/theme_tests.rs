mod keys;

use clap::Parser;
use crossterm::event::KeyCode;
use keys::{key, open, press};
use ratatui::{
    backend::TestBackend,
    style::{Color, Modifier, Style},
    Terminal,
};
use rowq::{
    config,
    theme::{Theme, Token},
    types::AppMode,
};
use std::path::Path;

const TOKYO: &str = include_str!("../themes/tokyo-night.yaml");
const GOGH: &str = r##"
name: TokyoNight
background: '#1A1B26'
foreground: '#C0CAF5'
color_01: '#15161E'
color_02: '#F7768E'
color_03: '#9ECE6A'
color_04: '#E0AF68'
color_05: '#7AA2F7'
color_06: '#BB9AF7'
color_07: '#7DCFFF'
color_08: '#A9B1D6'
color_09: '#414868'
color_10: '#F7768E'
color_11: '#9ECE6A'
color_12: '#E0AF68'
color_13: '#7AA2F7'
color_14: '#BB9AF7'
color_15: '#7DCFFF'
color_16: '#C0CAF5'
cursor: '#C0CAF5'
author: folke
variant: dark
"##;

#[test]
fn default_needs_no_files_and_keeps_everforest_styles() {
    let dir = tempfile::tempdir().unwrap();
    let appearance = config::load_at(Some(&dir.path().join("missing.toml")), None, false).unwrap();
    let theme = appearance.theme;
    assert!(appearance.theme_path.is_none());
    assert_eq!(theme.name, "Everforest Dark Medium");
    assert_eq!(
        theme.style(Token::UiBase).bg,
        Some(Color::Rgb(0x2D, 0x35, 0x3B))
    );
    assert_eq!(
        theme.style(Token::UiBase).fg,
        Some(Color::Rgb(0xD3, 0xC6, 0xAA))
    );
    assert_eq!(
        theme.normal_row_style(0).bg,
        Some(Color::Rgb(0x2D, 0x35, 0x3B))
    );
    assert_eq!(
        theme.normal_row_style(1).bg,
        Some(Color::Rgb(0x23, 0x2A, 0x2E))
    );
    assert_eq!(
        theme.style(Token::TableRowCursor).bg,
        Some(Color::Rgb(0xD3, 0xC6, 0xAA))
    );
    assert_eq!(
        theme.style(Token::TableCellCursor).bg,
        Some(Color::Rgb(0x83, 0xC0, 0x92))
    );
    assert_eq!(
        theme.style(Token::TableRowCursorMarked).bg,
        Some(Color::Rgb(0xDB, 0xBC, 0x7F))
    );
    assert_eq!(
        theme.style(Token::TableCellCursorMarked).bg,
        Some(Color::Rgb(0xE6, 0x98, 0x75))
    );
}

#[test]
fn native_and_gogh_files_load_without_a_config_file() {
    let dir = tempfile::tempdir().unwrap();
    for (name, yaml) in [("native.yaml", TOKYO), ("terminal.yml", GOGH)] {
        let path = dir.path().join(name);
        std::fs::write(&path, yaml).unwrap();
        let appearance = config::load_at(None, path.to_str(), false).unwrap();
        assert_eq!(
            appearance.theme.style(Token::UiBase).bg.unwrap(),
            Color::Rgb(0x1A, 0x1B, 0x26)
        );
        assert_eq!(
            appearance.theme.style(Token::UiError).fg.unwrap(),
            Color::Rgb(0xF7, 0x76, 0x8E)
        );
        assert_eq!(
            appearance.theme.chart_colors()[0],
            Color::Rgb(0x7A, 0xA2, 0xF7)
        );
        assert_eq!(
            appearance.theme_path,
            Some(std::fs::canonicalize(path).unwrap())
        );
    }
}

#[test]
fn invalid_themes_report_the_file_and_invalid_value() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.yaml");
    for value in ["#GG0000", "#123", "#１２３４５６", ""] {
        std::fs::write(&path, TOKYO.replace("#F7768E", value)).unwrap();
        let error = format!("{:#}", Theme::load(&path).unwrap_err());
        assert!(
            error.contains("bad.yaml") && error.contains("expected #RRGGBB"),
            "{error}"
        );
    }
    assert!(Theme::from_yaml("name: incomplete\npalette: {}\n").is_err());
    assert!(Theme::from_yaml(&TOKYO.replace("grey2:", "custom_color:")).is_ok());
    assert!(Theme::from_yaml(&TOKYO.replace("Tokyo Night", " ")).is_err());
    assert!(Theme::from_yaml("- not a palette").is_err());
    assert!(Theme::from_yaml(&GOGH.replace("#15161E", "#bad")).is_err());
    assert!(Theme::from_yaml(&GOGH.replace("cursor: '#C0CAF5'", "cursor: bad")).is_err());
}

#[test]
fn config_names_and_paths_are_relative_to_the_config_and_cli_wins() {
    let dir = tempfile::tempdir().unwrap();
    let themes = dir.path().join("themes");
    std::fs::create_dir(&themes).unwrap();
    std::fs::write(themes.join("tokyo-night.yaml"), TOKYO).unwrap();
    let path = dir.path().join("config.toml");
    for selection in ["tokyo-night", "themes/tokyo-night.yaml"] {
        std::fs::write(&path, format!("theme = {selection:?}\n")).unwrap();
        let appearance = config::load_at(Some(&path), None, true).unwrap();
        assert_eq!(appearance.theme.name, "Tokyo Night");
        assert_eq!(appearance.themes_dir, Some(themes.clone()));
        assert_eq!(appearance.config_path, Some(path.clone()));
        assert_eq!(
            config::load_at(Some(&path), Some("everforest"), true)
                .unwrap()
                .theme,
            Theme::default()
        );
    }
    std::fs::write(&path, "theme = 'missing.yaml'\n").unwrap();
    assert!(config::load_at(Some(&path), None, true).is_err());
    assert_eq!(
        config::load_at(Some(&path), Some("everforest"), true)
            .unwrap()
            .theme,
        Theme::default()
    );
    std::fs::write(&path, "theme = 3\n").unwrap();
    assert!(config::load_at(Some(&path), None, true).is_err());
    std::fs::write(&path, "theme = [\n").unwrap();
    assert!(config::load_at(Some(&path), None, true).is_err());
    assert!(config::load_at(Some(&dir.path().join("absent.toml")), None, true).is_err());
}

#[test]
fn theme_and_config_flags_do_not_consume_the_data_file() {
    let cli = rowq::Cli::try_parse_from([
        "rowq",
        "--theme",
        "preview.yml",
        "--config",
        "settings.toml",
        "data.csv",
    ])
    .unwrap();
    assert_eq!(cli.theme.as_deref(), Some("preview.yml"));
    assert_eq!(cli.config.as_deref(), Some(Path::new("settings.toml")));
    assert_eq!(cli.files, [Path::new("data.csv")]);
}

#[test]
fn mcp_does_not_load_appearance_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.toml");
    std::fs::write(&path, "this is not valid TOML [").unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_rowq"))
        .args(["--mcp", "--theme", "missing-theme.yaml", "--config"])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn cli_then_environment_then_config_choose_the_requested_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    std::fs::write(&path, "theme = 'config-choice.yaml'\n").unwrap();
    // Missing files make each selection observable before terminal initialization.
    // Use child-process environments so parallel tests do not share settings.
    for (cli, env, expected) in [
        (
            Some("cli-choice.yaml"),
            Some("env-choice.yaml"),
            "cli-choice.yaml",
        ),
        (None, Some("env-choice.yaml"), "env-choice.yaml"),
        (None, None, "config-choice.yaml"),
    ] {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_rowq"));
        command
            .arg("--config")
            .arg(&path)
            .arg("test_data/sample.csv")
            .env_remove("ROWQ_THEME")
            .stdin(std::process::Stdio::null());
        if let Some(env) = env {
            command.env("ROWQ_THEME", env);
        }
        if let Some(cli) = cli {
            command.arg("--theme").arg(cli);
        }
        let output = command.output().unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn live_preview_cancel_restores_and_enter_keeps_only_for_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tokyo-night.yaml");
    std::fs::write(&path, TOKYO).unwrap();
    let config = dir.path().join("config.toml");
    let contents = "theme = 'everforest'\n";
    std::fs::write(&config, contents).unwrap();
    let mut app = open("test_data/sample.csv", "salary");
    app.themes_dir = Some(dir.path().into());
    app.config_path = Some(config.clone());
    let original = app.theme.clone();
    press(&mut app, "z");
    app.status_message = "original status".into();
    press(&mut app, "t");
    assert_eq!(app.mode, AppMode::ThemeSelect);
    key(&mut app, KeyCode::Down);
    assert_eq!(app.theme.name, "Tokyo Night");
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.theme, original);
    assert!(app.theme_path.is_none());
    assert_eq!(app.status_message, "original status");
    assert_eq!(app.mode, AppMode::Normal);
    press(&mut app, "ztj");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.mode, AppMode::ThemeConfirm);
    assert_eq!(std::fs::read_to_string(&config).unwrap(), contents);
    press(&mut app, "n");
    assert_eq!(app.theme.name, "Tokyo Night");
    assert_eq!(app.mode, AppMode::Normal);
    assert!(app.theme_picker.is_none());
    assert_eq!(std::fs::read_to_string(config).unwrap(), contents);
    assert!(!app.stack.active().dataframe.modified);
    // An unrelated instance keeps its own default.
    assert_eq!(open("test_data/sample.csv", "salary").theme, original);
}

#[test]
fn picker_includes_external_cli_file_and_restores_it_on_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("outside.yaml");
    std::fs::write(&path, TOKYO).unwrap();
    let mut app = open("test_data/sample.csv", "salary");
    app.theme = Theme::load(&path).unwrap();
    app.theme_path = Some(std::fs::canonicalize(&path).unwrap());
    let original_path = app.theme_path.clone();
    press(&mut app, "zt");
    assert_eq!(app.theme_picker.as_ref().unwrap().index, 1);
    key(&mut app, KeyCode::Down); // Wrap back to embedded Everforest.
    assert_eq!(app.theme, Theme::default());
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.theme.name, "Tokyo Night");
    assert_eq!(app.theme_path, original_path);
}

#[test]
fn invalid_preview_does_not_replace_the_theme_or_close_the_picker() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("broken.yml"),
        TOKEN_THEME.replace("{palette.steel}", "{palette.missing}"),
    )
    .unwrap();
    let mut app = open("test_data/sample.csv", "salary");
    app.themes_dir = Some(dir.path().into());
    press(&mut app, "ztj");
    assert_eq!(app.theme, Theme::default());
    assert!(app.status_message.contains("broken.yml"));
    assert!(app.status_message.contains("missing palette reference"));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.mode, AppMode::ThemeSelect);
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.mode, AppMode::Normal);
}

#[test]
fn theme_picker_scrolls_to_the_previewed_file() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..30 {
        std::fs::write(dir.path().join(format!("theme-{i:02}.yaml")), TOKYO).unwrap();
    }
    let mut app = open("test_data/sample.csv", "salary");
    app.themes_dir = Some(dir.path().into());
    press(&mut app, "zt");
    key(&mut app, KeyCode::Up); // Wrap to the final theme.
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| rowq::ui::render(f, &mut app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        text.contains("theme-29"),
        "selected theme was outside the visible list"
    );
    assert_eq!(app.theme.name, "Tokyo Night");
}

#[test]
fn external_palette_reaches_tables_status_popups_and_charts() {
    let mut app = open("test_data/sample.csv", "salary");
    app.theme = Theme::from_yaml(TOKYO).unwrap();
    let theme = app.theme.clone();
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    for mode in [AppMode::Normal, AppMode::Help, AppMode::Chart] {
        app.mode = mode;
        terminal.draw(|f| rowq::ui::render(f, &mut app)).unwrap();
        let cells = terminal.backend().buffer().content();
        assert!(cells
            .iter()
            .any(|c| c.bg == theme.style(Token::UiBase).bg.unwrap()));
        assert!(cells
            .iter()
            .any(|c| c.bg == theme.style(Token::StatusBase).bg.unwrap()));
        if mode == AppMode::Normal {
            assert!(cells
                .iter()
                .any(|c| c.fg == theme.style(Token::TableCellCursor).fg.unwrap()
                    && c.bg == theme.style(Token::TableCellCursor).bg.unwrap()));
        } else if mode == AppMode::Help {
            assert!(cells
                .iter()
                .any(|c| c.fg == theme.style(Token::TableCellCursor).bg.unwrap()
                    && c.bg == theme.style(Token::UiBase).bg.unwrap()));
        } else {
            assert!(cells.iter().any(|c| c.fg == theme.chart_colors()[0]));
        }
    }
}

// Deliberately use palette names unrelated to Everforest and independently map
// component roles that previously shared one color.
const TOKEN_THEME: &str = r##"
schema_version: 1
name: Custom roles
variant: light
palette:
  paper: '#F0F1F2'
  ink: '#101112'
  steel: '#345678'
  stripe: '#D0D1D2'
  danger: '#FF1122'
  deletion: '#992233'
  amber: '#DD9900'
styles:
  ui.base: { fg: '{palette.ink}', bg: '{palette.paper}', modifiers: [bold] }
  ui.accent: { fg: '{palette.steel}' }
  ui.error: { fg: '{palette.danger}' }
  ui.warning: { fg: '{palette.amber}' }
  ui.selection: { bg: '#ABCDEF', modifiers: [] }
  table.header: { fg: '{palette.steel}', modifiers: [italic] }
  table.row.alternate: { bg: '{palette.stripe}' }
  table.row.marked: { fg: '{palette.amber}', modifiers: [underline] }
  table.row.cursor: { bg: '#AABBCC', modifiers: [bold] }
  table.row.cursor.marked: { bg: '#667788' }
  table.cell.cursor: { fg: '{palette.paper}', bg: '#112233', modifiers: [bold] }
  table.cell.cursor.marked: { bg: '#334455' }
  diff.removed: { fg: '{palette.deletion}' }
  table.header.active: { fg: '#123456' }
charts:
  series: ['{palette.steel}', '#FEDCBA']
"##;

#[test]
fn ui_roles_resolve_colors_and_inherit_component_defaults() {
    let theme = Theme::from_yaml(TOKEN_THEME).unwrap();
    assert_eq!(theme.variant, Some(rowq::theme::Variant::Light));
    let header = theme.style(Token::TableHeader);
    assert_eq!(header.fg, Some(Color::Rgb(0x34, 0x56, 0x78)));
    assert_eq!(header.bg, Some(Color::Rgb(0xF0, 0xF1, 0xF2)));
    assert_eq!(header.add_modifier, Modifier::ITALIC);
    assert_eq!(theme.style(Token::UiPopup), theme.style(Token::UiBase));
    assert_eq!(theme.style(Token::TableHeaderActive).bg, header.bg);
    assert_eq!(theme.style(Token::TableHeaderIcon).fg, header.fg);
    // An error patch must preserve the alternating background of the target row.
    assert!(theme.style(Token::UiError).bg.is_none());
    let error_cell = theme.normal_row_style(1).patch(theme.style(Token::UiError));
    assert_eq!(error_cell.bg, Some(Color::Rgb(0xD0, 0xD1, 0xD2)));
    assert_eq!(error_cell.fg, Some(Color::Rgb(0xFF, 0x11, 0x22)));
    assert_eq!(
        theme.chart_colors(),
        [Color::Rgb(0x34, 0x56, 0x78), Color::Rgb(0xFE, 0xDC, 0xBA)]
    );
}

#[test]
fn omitted_modifiers_inherit_and_an_empty_list_clears_them() {
    let inherited = Theme::from_yaml(TOKEN_THEME).unwrap();
    assert_eq!(
        inherited.style(Token::TableHeaderActive).add_modifier,
        Modifier::ITALIC
    );
    let cleared = Theme::from_yaml(&TOKEN_THEME.replace(
        "table.header.active: { fg: '#123456' }",
        "table.header.active: { fg: '#123456', modifiers: [] }",
    ))
    .unwrap();
    let style = Style::default()
        .add_modifier(Modifier::BOLD | Modifier::ITALIC)
        .patch(cleared.style(Token::TableHeaderActive));
    assert!(style.add_modifier.is_empty());
    assert!(cleared
        .style(Token::TableHeaderIconActive)
        .add_modifier
        .is_empty());
    assert_eq!(
        cleared.style(Token::TableHeaderActive).bg,
        inherited.style(Token::TableHeaderActive).bg
    );
}

#[test]
fn minimal_theme_supports_literal_colors_without_a_palette() {
    let theme = Theme::from_yaml(
        "schema_version: 1\nname: Minimal\nstyles:\n  ui.base: { fg: '#eeeeee', bg: '#111111' }\n",
    )
    .unwrap();
    assert_eq!(theme.style(Token::TableHeader), theme.style(Token::UiBase));
    assert_eq!(theme.chart_colors(), [Color::Rgb(0xEE, 0xEE, 0xEE)]);
    assert!(theme
        .style(Token::TableRowCursor)
        .add_modifier
        .contains(Modifier::REVERSED));
}

#[test]
fn state_patches_override_only_their_properties_after_content_styles() {
    let theme = Theme::from_yaml(TOKEN_THEME).unwrap();
    let content = theme
        .normal_row_style(1)
        .patch(theme.style(Token::DiffRemoved));
    let marked = content.patch(theme.cell_state_style(true, false, false));
    assert_eq!(marked.bg, Some(Color::Rgb(0xD0, 0xD1, 0xD2)));
    assert_eq!(marked.fg, Some(Color::Rgb(0xDD, 0x99, 0x00)));
    assert!(marked.add_modifier.contains(Modifier::UNDERLINED));
    let cursor_row = content.patch(theme.cell_state_style(false, true, false));
    assert_eq!(cursor_row.bg, Some(Color::Rgb(0xAA, 0xBB, 0xCC)));
    assert_eq!(cursor_row.fg, Some(Color::Rgb(0x99, 0x22, 0x33)));
    let cursor_cell = content.patch(theme.cell_state_style(false, true, true));
    assert_eq!(cursor_cell.bg, Some(Color::Rgb(0x11, 0x22, 0x33)));
    assert_eq!(cursor_cell.fg, Some(Color::Rgb(0xF0, 0xF1, 0xF2)));
    let marked_cursor = content.patch(theme.cell_state_style(true, true, true));
    assert_eq!(marked_cursor.bg, Some(Color::Rgb(0x33, 0x44, 0x55)));
    assert_eq!(marked_cursor.add_modifier, Modifier::BOLD);
}

#[test]
fn theme_validation_identifies_unknown_tokens_and_bad_references() {
    for (yaml, expected) in [
        (
            TOKEN_THEME.replace("schema_version: 1", "schema_version: 99"),
            "unsupported theme schema_version",
        ),
        (
            TOKEN_THEME.replace("table.header:", "table.heder:"),
            "table.heder",
        ),
        (
            TOKEN_THEME.replace(
                "ui.accent: { fg: '{palette.steel}' }",
                "ui.accent: { fg: '{palette.missing}' }",
            ),
            "styles.ui.accent.fg",
        ),
        (TOKEN_THEME.replace("[italic]", "[shiny]"), "shiny"),
        (
            TOKEN_THEME.replace("modifiers: [italic]", "modifiers: null"),
            "invalid type",
        ),
        (
            TOKEN_THEME.replace("fg: '{palette.steel}'", "foreground: '{palette.steel}'"),
            "foreground",
        ),
        (
            TOKEN_THEME.replace("paper: '#F0F1F2'", "paper: '{palette.ink}'"),
            "palette.paper",
        ),
        (
            TOKEN_THEME.replace("['{palette.steel}', '#FEDCBA']", "[]"),
            "charts.series",
        ),
        (
            TOKEN_THEME.replace("'#FEDCBA'", "'{palette.absent}'"),
            "charts.series[1]",
        ),
    ] {
        let error = format!("{:#}", Theme::from_yaml(&yaml).unwrap_err());
        assert!(
            error.contains(expected),
            "expected {expected:?} in {error:?}"
        );
    }
    let missing = TOKEN_THEME.replace(
        "ui.base: { fg: '{palette.ink}', bg: '{palette.paper}', modifiers: [bold] }",
        "ui.base: { fg: '{palette.ink}' }",
    );
    assert!(format!("{:#}", Theme::from_yaml(&missing).unwrap_err())
        .contains("ui.base requires both fg and bg"));
}

#[test]
fn resolved_theme_survives_removal_of_its_source_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("theme.yaml");
    std::fs::write(&path, TOKEN_THEME).unwrap();
    let theme = Theme::load(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let mut app = open("test_data/sample.csv", "salary");
    app.theme = theme;
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| rowq::ui::render(f, &mut app)).unwrap();
    assert!(terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .any(|c| c.fg == Color::Rgb(0x34, 0x56, 0x78)));
}

#[test]
fn schema_covers_the_runtime_tokens_and_the_fallback_order_is_valid() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../themes/schema.json")).unwrap();
    let properties = schema["properties"]["styles"]["properties"]
        .as_object()
        .unwrap();
    assert_eq!(properties.len(), Token::ALL.len());
    for &token in Token::ALL {
        assert!(
            properties.contains_key(token.key()),
            "missing schema entry for {}",
            token.key()
        );
        if let Some(parent) = token.parent() {
            assert!(
                (parent as usize) < (token as usize),
                "{} fallback must resolve first",
                token.key()
            );
        }
    }
}

#[test]
fn a_header_override_reaches_the_screen_without_recoloring_other_roles() {
    let mut file: serde_yaml_ng::Value = serde_yaml_ng::from_str(TOKYO).unwrap();
    file["styles"]["table.header"]["fg"] = "#123456".into();
    let custom = Theme::from_yaml(&serde_yaml_ng::to_string(&file).unwrap()).unwrap();
    let original = Theme::from_yaml(TOKYO).unwrap();
    assert_eq!(
        custom.style(Token::HelpHeading),
        original.style(Token::HelpHeading)
    );
    assert_eq!(
        custom.style(Token::TableHeaderActive),
        original.style(Token::TableHeaderActive)
    );
    assert_eq!(custom.chart_colors(), original.chart_colors());
    let mut app = open("test_data/sample.csv", "salary");
    app.theme = custom;
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| rowq::ui::render(f, &mut app)).unwrap();
    let cells = terminal.backend().buffer().content();
    let at = cells
        .windows(4)
        .position(|window| window.iter().map(|c| c.symbol()).collect::<String>() == "name")
        .unwrap();
    assert_eq!(cells[at].fg, Color::Rgb(0x12, 0x34, 0x56));
}

#[test]
fn palette_names_work_in_block_and_flow_styles_and_chart_series() {
    let block = r##"
schema_version: 1
name: Simple names
palette:
  fg: '#C0CAF5'
  bg: '#1A1B26'
  blue: '#7AA2F7'
styles:
  ui.base:
    fg: "fg"
    bg: bg
  table.header:
    fg: blue
    modifiers:
      - bold
charts:
  series:
    - blue
    - '#9ECE6A'
"##;
    let flow = r##"
schema_version: 1
name: Simple names
palette: { fg: '#C0CAF5', bg: '#1A1B26', blue: '#7AA2F7' }
styles:
  ui.base: { fg: fg, bg: bg }
  table.header: { fg: blue, modifiers: [bold] }
charts: { series: [blue, '#9ECE6A'] }
"##;
    let theme = Theme::from_yaml(block).unwrap();
    assert_eq!(theme, Theme::from_yaml(flow).unwrap());
    assert_eq!(
        theme.style(Token::TableHeader).fg,
        Some(Color::Rgb(0x7A, 0xA2, 0xF7))
    );
    assert_eq!(
        theme.style(Token::TableHeader).bg,
        Some(Color::Rgb(0x1A, 0x1B, 0x26))
    );
    assert_eq!(
        theme.chart_colors(),
        [Color::Rgb(0x7A, 0xA2, 0xF7), Color::Rgb(0x9E, 0xCE, 0x6A)]
    );
    let error = format!(
        "{:#}",
        Theme::from_yaml(&block.replace("fg: blue", "fg: missing")).unwrap_err()
    );
    assert!(
        error.contains("styles.table.header.fg") && error.contains("missing palette reference"),
        "{error}"
    );
}

#[test]
fn palette_names_take_precedence_over_unprefixed_hex_literals() {
    let file = r##"
schema_version: 1
name: Hex-like names
palette:
  abcdef: '#123456'
  '#abcdef': '#654321'
styles:
  ui.base: { fg: abcdef, bg: '#abcdef' }
  ui.accent: { fg: 'fedcba' }
"##;
    let theme = Theme::from_yaml(file).unwrap();
    assert_eq!(
        theme.style(Token::UiBase).fg,
        Some(Color::Rgb(0x12, 0x34, 0x56))
    );
    assert_eq!(
        theme.style(Token::UiBase).bg,
        Some(Color::Rgb(0xAB, 0xCD, 0xEF))
    );
    assert_eq!(
        theme.style(Token::UiAccent).fg,
        Some(Color::Rgb(0xFE, 0xDC, 0xBA))
    );
    let explicit = Theme::from_yaml(&file.replace("fg: abcdef", "fg: '{palette.abcdef}'")).unwrap();
    assert_eq!(explicit, theme);
}

#[test]
fn enter_offers_to_save_and_yes_creates_a_reloadable_user_preference() {
    let dir = tempfile::tempdir().unwrap();
    let theme_path = dir.path().join("tokyo-night.yaml");
    std::fs::write(&theme_path, TOKYO).unwrap();
    let config_path = dir.path().join("new-settings/rowq/config.toml");
    let mut app = open("test_data/sample.csv", "salary");
    app.themes_dir = Some(dir.path().into());
    app.config_path = Some(config_path.clone());
    press(&mut app, "ztj");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.mode, AppMode::ThemeConfirm);
    assert!(!config_path.exists());
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal.draw(|f| rowq::ui::render(f, &mut app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(text.contains("Save as default?") && text.contains("Use for this session"));
    press(&mut app, "y");
    assert_eq!(app.mode, AppMode::Normal);
    assert!(app.theme_picker.is_none());
    let appearance = config::load_at(Some(&config_path), None, true).unwrap();
    assert_eq!(appearance.theme.name, "Tokyo Night");
    assert_eq!(
        appearance.theme_path,
        Some(std::fs::canonicalize(theme_path).unwrap())
    );
    assert!(app.status_message.contains("Default theme saved"));

    // The embedded default can replace the saved external-file preference.
    press(&mut app, "ztk");
    key(&mut app, KeyCode::Enter);
    press(&mut app, "y");
    assert_eq!(app.theme, Theme::default());
    let appearance = config::load_at(Some(&config_path), None, true).unwrap();
    assert_eq!(appearance.theme, Theme::default());
    assert!(appearance.theme_path.is_none());
    assert!(std::fs::read_to_string(config_path)
        .unwrap()
        .contains("everforest"));
}

#[test]
fn leaving_the_save_prompt_keeps_preview_and_can_restore_the_original_theme() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("tokyo.yaml"), TOKYO).unwrap();
    let config = dir.path().join("config.toml");
    std::fs::write(&config, "theme = 'everforest'\n").unwrap();
    let original_config = std::fs::read(&config).unwrap();
    let mut app = open("test_data/sample.csv", "salary");
    app.themes_dir = Some(dir.path().into());
    app.config_path = Some(config.clone());
    press(&mut app, "ztj");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.mode, AppMode::ThemeSelect);
    assert_eq!(app.theme.name, "Tokyo Night");
    assert_eq!(std::fs::read(&config).unwrap(), original_config);
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.mode, AppMode::Normal);
    assert_eq!(app.theme, Theme::default());
    assert_eq!(std::fs::read(config).unwrap(), original_config);
}

#[test]
fn enter_in_the_save_prompt_defaults_to_this_session() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("tokyo.yaml"), TOKYO).unwrap();
    let config = dir.path().join("config.toml");
    let mut app = open("test_data/sample.csv", "salary");
    app.themes_dir = Some(dir.path().into());
    app.config_path = Some(config.clone());
    press(&mut app, "ztj");
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.mode, AppMode::Normal);
    assert_eq!(app.theme.name, "Tokyo Night");
    assert!(!config.exists());
}

#[test]
fn saving_changes_only_the_root_theme_and_preserves_config_comments() {
    let dir = tempfile::tempdir().unwrap();
    let theme = dir.path().join("Tokyo \"Night\".yaml");
    std::fs::write(&theme, TOKYO).unwrap();
    let path = dir.path().join("custom.toml");
    std::fs::write(&path, "# My preferences\ntheme = 'everforest' # favorite theme\n\n[layout]\nwidth = 80 # keep this\n").unwrap();
    config::save_theme(&path, Some(&theme)).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("# My preferences") && text.contains("# favorite theme"));
    assert!(text.contains("[layout]\nwidth = 80 # keep this\n"));
    assert_eq!(
        config::load_at(Some(&path), None, true).unwrap().theme.name,
        "Tokyo Night"
    );

    // Inserting a new root setting must not put it into the final TOML table.
    std::fs::write(&path, "# settings\n[layout]\nwidth = 80\n").unwrap();
    config::save_theme(&path, None).unwrap();
    let doc = std::fs::read_to_string(&path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    assert_eq!(doc["theme"].as_str(), Some("everforest"));
    assert_eq!(doc["layout"]["width"].as_integer(), Some(80));
}

#[test]
fn failed_saves_keep_the_config_and_allow_using_the_theme_for_this_session() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("tokyo.yaml"), TOKYO).unwrap();
    let path = dir.path().join("config.toml");
    let original = "[ invalid TOML";
    std::fs::write(&path, original).unwrap();
    let mut app = open("test_data/sample.csv", "salary");
    app.themes_dir = Some(dir.path().into());
    app.config_path = Some(path.clone());
    press(&mut app, "ztj");
    key(&mut app, KeyCode::Enter);
    press(&mut app, "y");
    assert_eq!(app.mode, AppMode::ThemeConfirm);
    assert_eq!(app.theme.name, "Tokyo Night");
    assert!(app
        .theme_picker
        .as_ref()
        .unwrap()
        .save_error
        .as_deref()
        .unwrap()
        .contains("invalid config"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    let mut terminal = Terminal::new(TestBackend::new(100, 40)).unwrap();
    terminal.draw(|f| rowq::ui::render(f, &mut app)).unwrap();
    let text: String = terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(text.contains("invalid config"));
    press(&mut app, "n");
    assert_eq!(app.mode, AppMode::Normal);
    assert_eq!(app.theme.name, "Tokyo Night");
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
}

#[test]
fn an_invalidated_preview_cannot_be_saved_as_the_preference() {
    let dir = tempfile::tempdir().unwrap();
    let theme = dir.path().join("tokyo.yaml");
    std::fs::write(&theme, TOKYO).unwrap();
    let path = dir.path().join("config.toml");
    let mut app = open("test_data/sample.csv", "salary");
    app.themes_dir = Some(dir.path().into());
    app.config_path = Some(path.clone());
    press(&mut app, "ztj");
    key(&mut app, KeyCode::Enter);
    std::fs::remove_file(theme).unwrap();
    press(&mut app, "y");
    assert_eq!(app.mode, AppMode::ThemeConfirm);
    assert!(!path.exists());
    assert!(app.theme_picker.as_ref().unwrap().save_error.is_some());
    press(&mut app, "n");
    assert_eq!(app.mode, AppMode::Normal);
    assert_eq!(app.theme.name, "Tokyo Night");
    assert!(!path.exists());
}

#[test]
fn filesystem_save_failures_leave_existing_files_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("blocked");
    std::fs::write(&blocker, "keep me").unwrap();
    assert!(config::save_theme(&blocker.join("config.toml"), None).is_err());
    assert_eq!(std::fs::read_to_string(blocker).unwrap(), "keep me");
    let invalid = dir.path().join("invalid.toml");
    for text in ["theme = 3\n", "not valid ["] {
        std::fs::write(&invalid, text).unwrap();
        assert!(config::save_theme(&invalid, None).is_err());
        assert_eq!(std::fs::read_to_string(&invalid).unwrap(), text);
    }
}

#[cfg(unix)]
#[test]
fn saving_follows_config_symlinks_and_preserves_file_permissions() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("dotfiles.toml");
    std::fs::write(&target, "theme = 'old' # keep comment\n").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();
    let config = dir.path().join("config.toml");
    symlink(&target, &config).unwrap();
    config::save_theme(&config, None).unwrap();
    assert!(std::fs::symlink_metadata(&config)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(std::fs::read_to_string(&target)
        .unwrap()
        .contains("# keep comment"));
    assert_eq!(
        std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(
        config::load_at(Some(&config), None, true).unwrap().theme,
        Theme::default()
    );
}

#[test]
fn switching_away_from_an_external_theme_keeps_it_available_when_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let external = dir.path().join("outside.yaml");
    std::fs::write(&external, TOKYO).unwrap();
    let external = std::fs::canonicalize(external).unwrap();
    // The external file is outside the directory scanned for installed themes.
    let themes_dir = dir.path().join("installed");
    std::fs::create_dir(&themes_dir).unwrap();
    let config_path = dir.path().join("config.toml");
    for save_preference in [false, true] {
        let mut app = open("test_data/sample.csv", "salary");
        app.theme = Theme::load(&external).unwrap();
        app.theme_path = Some(external.clone());
        app.themes_dir = Some(themes_dir.clone());
        app.config_path = Some(config_path.clone());
        press(&mut app, "zt");
        let choices: Vec<_> = app
            .theme_picker
            .as_ref()
            .unwrap()
            .choices
            .iter()
            .map(|c| c.path.clone())
            .collect();
        assert_eq!(choices, [None, Some(external.clone())]);
        key(&mut app, KeyCode::Up); // Choose embedded Everforest.
        key(&mut app, KeyCode::Enter);
        press(&mut app, if save_preference { "y" } else { "n" });
        assert_eq!(app.theme, Theme::default());
        press(&mut app, "zt");
        let reopened: Vec<_> = app
            .theme_picker
            .as_ref()
            .unwrap()
            .choices
            .iter()
            .map(|c| c.path.clone())
            .collect();
        assert_eq!(
            reopened, choices,
            "selection must not remove an external theme from the list"
        );
        assert_eq!(app.theme_picker.as_ref().unwrap().index, 0);
        key(&mut app, KeyCode::Down);
        assert_eq!(app.theme.name, "Tokyo Night");
    }
}

#[test]
fn reopening_refreshes_installed_themes_without_duplicating_remembered_files() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.yaml");
    let second = dir.path().join("second.yaml");
    std::fs::write(&first, TOKYO).unwrap();
    std::fs::write(&second, TOKYO).unwrap();
    let mut app = open("test_data/sample.csv", "salary");
    app.theme = Theme::load(&first).unwrap();
    app.theme_path = Some(std::fs::canonicalize(&first).unwrap());
    app.themes_dir = Some(dir.path().into());
    press(&mut app, "zt");
    assert_eq!(app.theme_picker.as_ref().unwrap().choices.len(), 3);
    // A file found both in the directory and in session sources occurs once.
    key(&mut app, KeyCode::Up);
    key(&mut app, KeyCode::Enter);
    press(&mut app, "n");
    assert_eq!(app.theme, Theme::default());
    let third = dir.path().join("third.yaml");
    std::fs::write(&third, TOKYO).unwrap();
    press(&mut app, "zt");
    assert_eq!(app.theme_picker.as_ref().unwrap().choices.len(), 4);
    key(&mut app, KeyCode::Esc);
    // Removing a file from disk still removes it from the available list.
    std::fs::remove_file(first).unwrap();
    press(&mut app, "zt");
    let choices = &app.theme_picker.as_ref().unwrap().choices;
    assert_eq!(choices.len(), 3);
    let third = std::fs::canonicalize(third).unwrap();
    assert!(choices
        .iter()
        .any(|choice| choice.path.as_deref() == Some(third.as_path())));
}
