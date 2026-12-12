# rowq themes

## Choose a theme

Everforest Dark Medium is embedded in the executable. No config file or installed
theme files are needed for the default appearance.

Use an external theme for one run, or explicitly select the embedded default:

```sh
rowq --theme ./themes/tokyo-night.yaml data.csv
rowq --theme everforest data.csv
```

## Preview and save a preference

Put `.yaml` or `.yml` files in `~/.config/rowq/themes/`, then press `zt`.
Use arrows or `j`/`k` to cycle themes, then Enter to choose one.
At the "Save as default?" prompt, press `y` to save the preference, or `n`/Enter
to use it for this session. Esc returns to the picker; Esc in the picker restores
the previous theme. The picker includes the embedded default and any file
selected with `--theme` or the saved preference. External files remain available
in the picker for the rest of the session after switching to another theme.

Theme files are read at startup and when previewed or chosen in the picker.
To see saved edits, open `zt` and choose the theme again. Invalid previews keep
the last valid theme and report an error in the status bar.

## Configuration

Saving creates or updates `~/.config/rowq/config.toml`, preserving existing
settings and comments. External themes are saved as absolute file paths;
Everforest is saved as `everforest`. You can also edit the preference directly:

```toml
theme = "tokyo-night"
```

This finds `themes/tokyo-night.yaml` or `themes/tokyo-night.yml` beside the config
file. You can also give a file path, relative to the config file. `--theme` and
`ROWQ_THEME` paths are relative to the working directory. Selection precedence is
`--theme`, `ROWQ_THEME`, config, then embedded Everforest.

The config location respects `$XDG_CONFIG_HOME/rowq/config.toml`, falling back to
`~/.config/rowq/config.toml` on Linux and macOS. Installed themes are discovered
in the adjacent `themes/` directory. `--config <path>` selects another config
file and its adjacent `themes/` directory. Missing optional config files use the
default; invalid config or requested themes report an error before entering the
terminal UI. The MCP server does not load appearance settings.

## Theme format, version 1

A theme contains named colors and styles for UI roles. Palette names are chosen
by the author; the supported style tokens are defined by rowq. Themes are resolved
when loaded or previewed. Drawing uses the resolved styles held in memory.

To develop a theme, launch `rowq --theme ./my-theme.yaml data.csv` or select it
with `zt`, then edit and save the file. Open `zt` and choose the theme again to
load your changes. Invalid edits and missing files keep the last valid theme and
report an error in the status bar.

```yaml
schema_version: 1
name: My theme
variant: dark
palette:
  canvas: '#1A1B26'
  ink: '#C0CAF5'
  accent: '#7AA2F7'
styles:
  ui.base: {fg: ink, bg: canvas}
  table.header: {fg: accent, modifiers: [bold]}
  table.row.cursor: {bg: '#24283B', modifiers: []}
  table.cell.cursor: {fg: canvas, bg: accent}
charts:
  series: [accent, '#9ECE6A', '#BB9AF7']
```

## Fields and validation

- `schema_version`: required, currently `1`.
- `name`: required, a nonempty display name.
- `variant`: optional, `dark` or `light`. This is metadata.
- `palette`: optional map of freely named, quoted six-digit RGB colors. A leading
  `#` is recommended and accepted. All entries are validated, including unused ones.
- `styles`: map of supported UI tokens. `ui.base` must specify both `fg` and `bg`.
- `charts.series`: optional nonempty list of color values. When omitted, it uses
  `ui.accent.fg`, falling back to `ui.base.fg`.

Colors in styles and chart series can be palette names such as `fg: accent` or
quoted RGB literals such as `fg: '#7AA2F7'`. Names resolve directly to palette
entries. A value beginning with `#` is always a literal color. Quote colors so
YAML treats them as values rather than comments.

Explicit references such as `"{palette.accent}"` and unprefixed six-digit hex
literals remain accepted. Bare names take precedence over unprefixed hex, so a
palette color named `abcdef` can be used as `fg: abcdef`; `fg: '#abcdef'` selects
the literal color.
Unknown style tokens, properties, modifiers, palette references, and schema
versions produce an error. Failed live previews keep the last valid theme active.

The examples use YAML's compact **flow style** for individual styles, such as
`table.header: { fg: accent, modifiers: [bold] }`. YAML's indented **block style**
is also supported. Both forms have the same meaning.

Associate [schema.json](schema.json) with theme files in your editor for completion
and validation. [everforest.yaml](everforest.yaml) and
[tokyo-night.yaml](tokyo-night.yaml) are complete examples. Everforest is compiled
into the binary; its source file is needed only when building rowq.

## Styles, inheritance, and patches

A style supports `fg`, `bg`, and `modifiers`. Omitted properties inherit from the
fallback token listed below. The fallback relationships are explicit; the dots
in token names organize the vocabulary rather than defining a general cascade.

For example, `table.header` falls back to `table.base`, which falls back to
`ui.base`. A theme that sets only the header foreground inherits its background
and modifiers from the base style.

State and content styles are partial patches. For example, `diff.removed` falls
back to `ui.error`, then `ui.text`. The default `ui.text` is an empty patch, so an
error foreground preserves the background and other attributes of the target
row. The surrounding component supplies its base style.

Modifier handling is explicit:

- Omit `modifiers` to inherit the fallback's modifier behavior.
- Set `modifiers: []` to clear inherited modifiers, including modifiers on the
  content being patched at rendering time.
- A nonempty list replaces the inherited modifier set.

Supported modifiers: `bold`, `dim`, `italic`, `underline`, `reversed`,
`crossed_out`, `slow_blink`, `rapid_blink`, and `hidden`.

Tokens with no fallback start as empty patches, except `ui.selection`, which
starts with `modifiers: [reversed]`. A theme using a colored selection background
can specify `modifiers: []` to clear reversal. Component backgrounds and ordinary
text ultimately come from `ui.base`; omitted tokens introduce no Everforest colors.

## Table state precedence

Cell styles are applied in this order, with each patch changing only specified
properties:

1. `table.row` or `table.row.alternate` for the visible row index.
2. Content styles for NULL, negative currency, diff status and changed cells,
   then directory-browser file types where applicable.
3. `table.row.marked` when the row is marked.
4. `table.row.cursor` or `table.row.cursor.marked` on the cursor row.
5. `table.cell.cursor` or `table.cell.cursor.marked` at the cursor intersection.

On a marked row outside the cursor row, a changed diff cell additionally applies
`diff.cell.changed.marked`. This allows readable foreground/background pairs when
both the marked-row text and the changed-cell background use the same accent.
Cursor styles have the final say on the cursor row and cell. A marked row is a
persistent user selection; the cursor identifies the current keyboard position.

## Token fallback reference

Each entry can be overridden independently. Base tokens style whole components;
text, border, content, and state tokens are patches applied to those components.
Chart bar-value styles patch the series background supplied by the renderer.

| Token | Fallback |
| --- | --- |
| `ui.base` | Required base |
| `ui.text` | Empty patch |
| `ui.text.muted` | `ui.text` |
| `ui.accent` | `ui.text` |
| `ui.error` | `ui.text` |
| `ui.warning` | `ui.text` |
| `ui.success` | `ui.text` |
| `ui.border` | Empty patch |
| `ui.selection` | Reversed patch |
| `ui.focus` | Empty patch |
| `ui.popup` | `ui.base` |
| `ui.loading` | `ui.warning` |
| `table.base` | `ui.base` |
| `table.border` | `ui.border` |
| `table.scrollbar` | `ui.text.muted` |
| `table.header` | `table.base` |
| `table.header.active` | `table.header` |
| `table.header.icon` | `table.header` |
| `table.header.icon.active` | `table.header.active` |
| `table.row` | `table.base` |
| `table.row.alternate` | `table.row` |
| `table.row.marked` | `ui.warning` |
| `table.row.cursor` | `ui.selection` |
| `table.row.cursor.marked` | `table.row.cursor` |
| `table.cell.cursor` | `table.row.cursor` |
| `table.cell.cursor.marked` | `table.cell.cursor` |
| `table.cell.null` | `ui.text.muted` |
| `table.cell.negative` | `ui.error` |
| `table.footer` | `table.base` |
| `diff.added` | `ui.success` |
| `diff.removed` | `ui.error` |
| `diff.changed` | `ui.warning` |
| `diff.cell.changed` | `diff.changed` |
| `diff.cell.changed.marked` | `diff.cell.changed` |
| `browser.directory` | `ui.accent` |
| `browser.supported` | `ui.success` |
| `browser.unsupported` | `ui.error` |
| `status.base` | `ui.base` |
| `status.mode` | `ui.accent` |
| `status.marked` | `ui.warning` |
| `input.base` | `ui.popup` |
| `input.border` | `ui.border` |
| `input.prompt` | `ui.warning` |
| `popup.border` | `ui.border` |
| `popup.hint` | `ui.text.muted` |
| `popup.error` | `ui.error` |
| `confirm.border` | `ui.error` |
| `confirm.text` | `ui.warning` |
| `list.base` | `ui.popup` |
| `list.focus` | `ui.selection` |
| `list.cursor` | `list.focus` |
| `list.marked` | `ui.success` |
| `list.context` | `ui.success` |
| `list.conflict` | `ui.error` |
| `help.base` | `ui.popup` |
| `help.border` | `popup.border` |
| `help.heading` | `ui.accent` |
| `form.base` | `ui.popup` |
| `form.border` | `popup.border` |
| `form.label` | `ui.text` |
| `form.label.focused` | `ui.warning` |
| `form.value` | `ui.text` |
| `form.error` | `ui.error` |
| `form.focus` | `ui.focus` |
| `form.separator` | `ui.border` |
| `form.warning` | `ui.warning` |
| `form.hint` | `popup.hint` |
| `sql.base` | `ui.popup` |
| `sql.border` | `ui.error` |
| `sql.warning` | `ui.error` |
| `sql.hint` | `popup.hint` |
| `sql.update` | `diff.changed` |
| `sql.insert` | `diff.added` |
| `sql.delete` | `diff.removed` |
| `sql.schema` | `ui.accent` |
| `chart.base` | `ui.base` |
| `chart.axis` | `ui.text.muted` |
| `chart.line` | `ui.accent` |
| `chart.cursor` | `ui.warning` |
| `chart.label` | `ui.text.muted` |
| `chart.label.cursor` | `ui.warning` |
| `chart.value` | `ui.text` |
| `chart.value.cursor` | `ui.warning` |
| `chart.bar.value` | Empty patch |
| `chart.bar.value.cursor` | `chart.bar.value` |

## Terminal palette imports

[Gogh-compatible YAML palettes](https://github.com/Gogh-Co/Gogh) load directly:
`name`, `background`, `foreground`, and `color_01` through `color_16`. No downloads
happen at startup. The adapter validates the terminal colors, derives surface
shades, and applies the embedded default role
mapping using the imported palette. Use the native format to customize individual
UI roles. CLI selection, config settings, and the live preview picker work with
both formats.
