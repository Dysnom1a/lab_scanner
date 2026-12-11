use nsh_base::theme;
use nsh_core::prelude::*;

use crate::pages::{dashboard::dashboard_page, review::review_page};
use crate::store::{AppStore, Tab};
use crate::ui::bottom_nav_tab;

pub fn shell(store: AppStore) -> impl IntoElement {
    let s_tab_dash = store.clone();
    let s_tab_review = store.clone();
    let s_body = store.clone();

    view()
        .flex_1()
        .flex_col()
        .bg(move || theme().background)
        .child(
            view()
                .flex_row()
                .items_center()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(move || theme().border)
                .child(
                    text("离线医疗化验单解析引擎 (NSH)")
                        .flex_1()
                        .truncate()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(move || theme().foreground),
                ),
        )
        .child(
            view()
                .px_4()
                .py_2()
                .bg(move || theme().muted)
                .border_b_1()
                .border_color(move || theme().border)
                .child(
                    text(move || store.status_message.get())
                        .text_xs()
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .flex_1()
                .child(
                    when(
                        move || s_body.active_tab.get() == Tab::Review,
                        {
                            let s = store.clone();
                            move || review_page(s.clone())
                        },
                    )
                    .otherwise({
                        let s = store.clone();
                        move || dashboard_page(s.clone())
                    }),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .border_t_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .child(bottom_nav_tab(
                    "趋势看板",
                    move || s_tab_dash.active_tab.get() == Tab::Dashboard,
                    {
                        let s = store.clone();
                        move || s.active_tab.set(Tab::Dashboard)
                    },
                ))
                .child(bottom_nav_tab(
                    "识别录入",
                    move || s_tab_review.active_tab.get() == Tab::Review,
                    {
                        let s = store.clone();
                        move || s.active_tab.set(Tab::Review)
                    },
                )),
        )
}
