use crate::theme::Token;
use crate::ui::popup::centered_rect;
use ratatui::{
    layout::Rect,
    widgets::{Block, Borders, Clear, List, ListItem},
    Frame,
};

pub fn render_type_select_popup(frame: &mut Frame, app: &crate::app::App, area: Rect) {
    let theme = &app.theme;
    use crate::types::ColumnType;
    let popup_area = centered_rect(40, 50, area);
    frame.render_widget(Clear, popup_area);

    let items: Vec<ListItem> = ColumnType::all()
        .iter()
        .enumerate()
        .map(|(i, ct)| {
            let is_active = i == app.type_select.index;
            let prefix = if is_active { "▶ " } else { "  " };
            let text = format!("{}{}", prefix, ct.display_name());
            let style = if is_active {
                theme.style(Token::ListCursor)
            } else {
                theme.style(Token::ListBase)
            };
            ListItem::new(text).style(style)
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .title(" Select Column Type (↑↓ navigate, Enter apply, Esc cancel) ")
            .borders(Borders::ALL)
            .style(theme.style(Token::ListBase))
            .border_style(theme.style(Token::PopupBorder)),
    );
    frame.render_widget(list, popup_area);
}

pub fn render_currency_popup(frame: &mut Frame, app: &crate::app::App, area: Rect) {
    let theme = &app.theme;
    use crate::types::CurrencyKind;
    let popup_area = centered_rect(40, 40, area);
    frame.render_widget(Clear, popup_area);

    let items: Vec<ListItem> = CurrencyKind::all()
        .iter()
        .enumerate()
        .map(|(i, ck)| {
            let is_active = i == app.type_select.currency_index;
            let prefix = if is_active { "▶ " } else { "  " };
            let text = format!("{}{}", prefix, ck.display_name());
            let style = if is_active {
                theme.style(Token::ListCursor)
            } else {
                theme.style(Token::ListBase)
            };
            ListItem::new(text).style(style)
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .title(" Select Currency (↑↓ navigate, Enter apply, Esc back) ")
            .borders(Borders::ALL)
            .style(theme.style(Token::ListBase))
            .border_style(theme.style(Token::PopupBorder)),
    );
    frame.render_widget(list, popup_area);
}
