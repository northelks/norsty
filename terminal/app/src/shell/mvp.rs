//! The MVP chip and its window: what is real here and what is not.

use super::*;

impl Shell {
    /// The MVP chip (stage D): an orange border where the time controls were; a click opens
    /// the window that says what the app is showing.
    pub(super) fn mvp_chip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("mvp-chip")
            .flex()
            .items_center()
            .px(px(10.))
            .py(px(3.))
            .ml(px(10.))
            .border_1()
            .border_color(t::mvp())
            .bg(t::alpha(t::mvp(), if self.mvp_open { 0.22 } else { 0.08 }))
            .hover(|d| d.bg(t::alpha(t::mvp(), 0.18)))
            .cursor_pointer()
            .child(num("MVP", 10.5, t::mvp()))
            .on_click(cx.listener(|s, _, _, cx| {
                s.mvp_open = !s.mvp_open;
                cx.notify();
            }))
            .into_any_element()
    }

    /// The MVP window: the project is an MVP, what is synthetic, what the agents are, and
    /// the way to the user's own Alpaca paper (data only).
    pub(super) fn mvp_window(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let own = crate::hub::own_alpaca();
        let para = |s: &'static str| t::body(s, 12.5, t::text_a(0.86));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(para("Norsty is an MVP of a terminal for quant development: write a strategy in Rust, test it on history, look into every decision and run it on Alpaca paper. Three agents work beside you: one studies a question and has its finding criticised, one watches the news, one trades the strategy on paper."))
            .child(if own {
                para("Everything here is your own Alpaca paper data and your own store. The agents call Claude on your subscription when you start them.")
            } else {
                para("Everything you see is a demo for a first look. The fifty companies are real names with synthetic prices, made by a seeded model; their profiles and reports are real, from SEC EDGAR. Today's session is played live from prepared minutes and starts again at its end.")
            })
            .when(!own, |d| d.child(para("The agents show a recorded run. Positions and orders come from an emulated broker; no order goes anywhere.")))
            .child(para("Not financial advice. Paper trading only."));
        let action = if own {
            btn("mvp-demo", "Back to the demo market").on_click(
                cx.listener(|s, _, _, cx| s.hub.update(cx, |h, cx| h.use_own_alpaca(false, cx))),
            )
        } else {
            btn("mvp-connect", "Connect your own Alpaca paper").primary().on_click(cx.listener(
                |s, _, w, cx| {
                    s.mvp_open = false;
                    s.open_place("settings", w, cx);
                },
            ))
        };
        norsty_ui::overlay::modal(
            "mvp-window",
            "Norsty · MVP",
            560.0,
            body,
            vec![
                btn("mvp-close", "Close")
                    .kbd("Esc")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.mvp_open = false;
                        cx.notify();
                    }))
                    .into_any_element(),
                action.into_any_element(),
            ],
        )
        .into_any_element()
    }
}
