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

/// Listens on `~/.norsty/app.sock`: a second start connects, and this window comes forward.
/// Nothing listens when another Terminal already does (a shot beside the open app).
pub(super) fn one_instance(w: &mut Window, cx: &mut Context<Shell>) {
    use std::os::unix::net::{UnixListener, UnixStream};
    let path = crate::prefs::dir().join("app.sock");
    if UnixStream::connect(&path).is_ok() {
        return;
    }
    let bound = std::fs::create_dir_all(crate::prefs::dir())
        .and_then(|()| if path.exists() { std::fs::remove_file(&path) } else { Ok(()) })
        .and_then(|()| UnixListener::bind(&path));
    let listener = match bound {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("one instance: {}: {e}", path.display());
            return;
        }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || while listener.accept().is_ok_and(|_| tx.send(()).is_ok()) {});
    cx.spawn_in(w, async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            if rx.try_iter().count() == 0 {
                continue;
            }
            let shown = this.update_in(cx, |_, w, cx| {
                cx.activate(true);
                w.activate_window();
            });
            if shown.is_err() {
                break;
            }
        }
    })
    .detach();
}
