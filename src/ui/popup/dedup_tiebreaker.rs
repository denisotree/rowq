use crate::theme::Token;
use crate::ui::popup::centered_rect;
use ratatui::{
    layout::Rect,
    widgets::{Block, Borders, Clear, List, ListItem},
    Frame,
};

pub fn render_dedup_tiebreaker_popup(frame: &mut Frame, app: &crate::app::App, area: Rect) {
    let theme = &app.theme;
    let popup_area = centered_rect(50, 60, area);
    frame.render_widget(Clear, popup_area);

    let s = app.stack.active();
    let st = &app.dedup_tiebreaker;

    let items: Vec<ListItem> = st
        .options
        .iter()
        .enumerate()
        .map(|(i, opt)| {
            let is_active = i == st.select_index;
            let prefix = if is_active { "> " } else { "  " };
            let label = match opt {
                None => "[Random]".to_string(),
                Some((col, desc)) => {
                    let name = s
                        .dataframe
                        .columns
                        .get(*col)
                        .map(|c| c.name.as_str())
                        .unwrap_or("?");
                    let dir = if *desc {
                        "DESC (keep max)"
                    } else {
                        "ASC (keep min)"
                    };
                    format!("{}  {}", name, dir)
                }
            };
            let text = format!("{}{}", prefix, label);
            let mut style = theme.style(Token::ListBase);
            if is_active {
                style = style.patch(theme.style(Token::ListFocus));
            }
            ListItem::new(text).style(style)
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .title(" Smart dedup: pick tiebreaker (Enter to apply, Esc to cancel) ")
            .borders(Borders::ALL)
            .style(theme.style(Token::ListBase))
            .border_style(theme.style(Token::PopupBorder)),
    );
    frame.render_widget(list, popup_area);
}
