//! The pixel inspector and the socket a second start talks to.

use super::*;

impl Shell {
    /// The pixel inspector (plan 11.15): a crosshair at each ⌥-click with its place in
    /// logical and device pixels, and between two clicks the distance, to check alignment.
    pub(super) fn inspector(&self, w: &Window) -> Option<AnyElement> {
        if self.inspect.is_empty() {
            return None;
        }
        let scale = w.scale_factor();
        let mut layer = div().absolute().top_0().left_0().size_full();
        for p in &self.inspect {
            let (x, y) = (f32::from(p.x), f32::from(p.y));
            layer = layer
                .child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top_0()
                        .w(px(1.))
                        .h_full()
                        .bg(t::alpha(t::up_c(), 0.8)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(y))
                        .left_0()
                        .h(px(1.))
                        .w_full()
                        .bg(t::alpha(t::up_c(), 0.8)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(x + 8.))
                        .top(px(y + 8.))
                        .px(px(6.))
                        .py(px(3.))
                        .bg(t::alpha(t::bg0(), 0.92))
                        .border_1()
                        .border_color(t::alpha(t::up_c(), 0.6))
                        .child(num(
                            format!(
                                "x {x:.0} · y {y:.0} · {scale}× = {:.0}, {:.0}",
                                x * scale,
                                y * scale
                            ),
                            10.5,
                            t::text(),
                        )),
                );
        }
        if let [a, b] = self.inspect[..] {
            let (dx, dy) = (f32::from(b.x - a.x), f32::from(b.y - a.y));
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(f32::from(b.x) + 8.))
                    .top(px(f32::from(b.y) + 30.))
                    .px(px(6.))
                    .py(px(3.))
                    .bg(t::alpha(t::bg0(), 0.92))
                    .border_1()
                    .border_color(t::alpha(t::paper(), 0.7))
                    .child(num(format!("Δ {dx:.0} × {dy:.0} px"), 10.5, t::paper())),
            );
        }
        Some(layer.into_any_element())
    }
}

/// Takes files from `norsty view` and a second start over `~/.norsty/app.sock` and opens
/// them in Runs (one window, reused; plan 11.3, 11.16); `{"show": true}` only brings the
/// window forward.
pub(super) fn lab_socket(w: &mut Window, cx: &mut Context<Shell>) {
    use std::io::BufRead;
    let path = crate::prefs::dir().join("app.sock");
    if std::os::unix::net::UnixStream::connect(&path).is_ok() {
        return;
    }
    if let Some(dir) = path.parent()
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        eprintln!("lab: {}: {e}", dir.display());
        return;
    }
    if path.exists()
        && let Err(e) = std::fs::remove_file(&path)
    {
        eprintln!("lab: {}: {e}", path.display());
    }
    let listener = match std::os::unix::net::UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("lab: {}: {e}", path.display());
            return;
        }
    };
    let (tx, rx) = std::sync::mpsc::channel::<Option<(std::path::PathBuf, bool)>>();
    // `norsty .`: a folder of strategies, flagged by `true`.
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let mut line = String::new();
            if std::io::BufReader::new(s).read_line(&mut line).is_err() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            let got = v["file"]
                .as_str()
                .map(|f| (std::path::PathBuf::from(f), false))
                .or_else(|| v["dir"].as_str().map(|d| (std::path::PathBuf::from(d), true)));
            if (got.is_some() || v["show"] == true) && tx.send(got).is_err() {
                return;
            }
        }
    });
    cx.spawn_in(w, async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let mut asks = Vec::new();
            while let Ok(f) = rx.try_recv() {
                asks.push(f);
            }
            if asks.is_empty() {
                continue;
            }
            let file = asks.into_iter().flatten().last();
            let opened = this.update_in(cx, |s, w, cx| {
                match file {
                    Some(_) => s.set_section(Section::Agents, w, cx),
                    None => {}
                }
                cx.activate(true);
                w.activate_window();
            });
            if opened.is_err() {
                break;
            }
        }
    })
    .detach();
}
