//! A quiet line that opens and closes what is under it ([`disclosure`]): details most
//! people don't need, such as how a connection was made.

use gpui::{App, SharedString, Window, prelude::*, px};

use super::{
    Icon, KeyboardFocus,
    a11y::{Accessible, Role},
};
use crate::theme::{self, ink, radius, text, weights};

/// `label` after a chevron that points down while `open`. `toggle` opens and closes it;
/// the caller shows the details under it while it is open.
pub fn disclosure(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    open: bool,
    toggle: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let (id, label) = (id.into(), label.into());
    let press = toggle.clone();
    gpui::div()
        .id(id.clone())
        .accessible(Role::Button, id, label.clone())
        .keyboard_focus()
        // as wide as its words, so the rest of the line isn't pressed by accident
        .self_start()
        .rounded(radius::DEFAULT)
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .py_1()
        .cursor_pointer()
        .text_size(theme::text_size(text::SMALL))
        .font_weight(weights::MEDIUM.into())
        .text_color(ink::secondary())
        .hover(|this| this.text_color(ink::text()))
        .child(
            if open {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            }
            .render(px(10.), ink::muted()),
        )
        .child(label)
        .expandable(open, toggle)
        .on_press(move |_, window, cx| press(window, cx))
}
