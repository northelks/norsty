//! Windows and places: the tray, saved windows, and opening a place.

use super::*;

impl Shell {
    /// The menu-bar item: the open positions, most profitable first (2026-11-30: no orders).
    pub(super) fn tray_lists(&self, cx: &App) -> (Vec<(String, String)>, f64) {
        let w = &self.hub.read(cx).world;
        let mut pos: Vec<_> = w
            .positions
            .iter()
            .map(|p| (p.s.clone(), p.qty, w.pl(p), w.pl(p) / (p.avg * p.qty.abs() as f64).max(1.0)))
            .collect();
        pos.sort_by(|a, b| b.2.total_cmp(&a.2));
        let positions = pos
            .iter()
            .map(|(s, q, pl, r)| {
                (
                    s.clone(),
                    format!(
                        "{s:<6} x{}{}   {}{:.0}   {:+.1} %",
                        q.abs(),
                        if *q < 0 { " short" } else { "" },
                        if *pl >= 0.0 { "+$" } else { "−$" },
                        pl.abs(),
                        r * 100.0
                    ),
                )
            })
            .collect();
        let total = pos.iter().map(|p| p.2).sum();
        (positions, total)
    }

    pub(super) fn tray_clicks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(tray) = &self.tray else { return };
        let (positions, total) = self.tray_lists(cx);
        tray.update(&positions, total);
        for tag in nt_mac::tray::take_clicks() {
            use nt_mac::tray::{OPEN, POSITION, QUIT};
            match tag {
                QUIT => cx.quit(),
                OPEN => {}
                _ => {
                    if let Some(s) =
                        positions.get((tag - POSITION).max(0) as usize).map(|p| p.0.clone())
                    {
                        self.hub.update(cx, |h, cx| h.set_symbol(&s, cx));
                        self.set_section(Section::Market, w, cx);
                    }
                }
            }
            cx.activate(true);
            w.activate_window();
        }
    }

    pub(super) fn save_windows(&mut self, cx: &mut Context<Self>) {
        let d = self.desk.read(cx);
        let open: Vec<String> =
            d.wins.iter().filter(|w| places::persists(&w.key)).map(|w| w.key.to_string()).collect();
        let rects: Vec<crate::prefs::WinRect> = d
            .wins
            .iter()
            .map(|w| crate::prefs::WinRect {
                key: w.key.to_string(),
                x: w.rect.x,
                y: w.rect.y,
                w: w.rect.w,
                h: w.rect.h,
            })
            .collect();
        self.hub.update(cx, |h, _| {
            for r in rects {
                h.prefs.windows.retain(|x| x.key != r.key);
                h.prefs.windows.push(r);
            }
            h.prefs.open_windows = open;
            h.save();
        });
    }

    pub fn open_place(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.open_place_with(key, None, w, cx)
    }

    pub fn open_place_with(
        &mut self,
        key: &str,
        arg: Option<places::Arg>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            "market" | "research" => return self.set_section(Section::Market, w, cx),
            "strategies" => return self.set_section(Section::Strategies, w, cx),
            "agents" => return self.set_section(Section::Agents, w, cx),
            "data" | "system" => {
                return self.open_place_with("settings", Some(places::Arg::Tab(2)), w, cx);
            }
            _ => {}
        }
        let wkey = places::window_key(key, arg.as_ref());
        if self.desk.read(cx).is_open(&wkey) && arg.is_none() {
            self.desk.update(cx, |d, cx| d.raise(&wkey, cx));
            return;
        }
        if self.desk.read(cx).is_open(&wkey) {
            self.desk.update(cx, |d, cx| d.close(&wkey, cx));
        }
        let Some(p) = places::make(key, arg, w, cx) else {
            self.toasts
                .update(cx, |t, cx| t.push("Not here yet", key.to_string(), ToastKind::Warn, cx));
            return;
        };
        // A saved size much smaller than the place's own (an older, smaller layout) gives way to it.
        let saved =
            self.hub.read(cx).prefs.rect(&wkey).map(|r| Rect { x: r.x, y: r.y, w: r.w, h: r.h });
        let rect = match (saved, p.rect) {
            (Some(s), Some(d)) if s.w < d.w * 0.7 => Some(d),
            (s, d) => s.or(d),
        };
        self.desk.update(cx, |d, cx| d.open(wkey, p.title, p.code, p.icon, p.view, rect, cx));
        self.hub.update(cx, |h, _| h.log_cmd(&format!("open {key}")));
    }
}
