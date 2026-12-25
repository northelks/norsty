//! Synthetic mouse input for the control port. GPUI keeps its own event dispatch private,
//! so the events go in where real ones do: an `NSEvent` made in this process and handed to
//! the window with `sendEvent:`. Nothing is posted to the system, the cursor does not move,
//! other apps see nothing, and no Accessibility permission is needed. Points are in the
//! window's own coordinates (top-left origin), as GPUI uses them. Main thread only.

use core_graphics::event::{CGEvent, ScrollEventUnit};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSScreen, NSWindow,
};
use objc2_foundation::NSPoint;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventSetLocation(event: *mut std::ffi::c_void, location: CGPoint);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mouse {
    Move,
    Down,
    Up,
    Drag,
}

/// The largest window of the app: the main desk (torn-off windows are smaller).
pub(crate) fn target(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(mtm);
    let wins = app.windows();
    let mut best: Option<(f64, Retained<NSWindow>)> = None;
    for w in wins.iter() {
        let f = w.frame();
        let area = f.size.width * f.size.height;
        if best.as_ref().is_none_or(|(a, _)| area > *a) {
            best = Some((area, w));
        }
    }
    best.map(|b| b.1)
}

fn flags(shift: bool, cmd: bool) -> NSEventModifierFlags {
    let mut f = NSEventModifierFlags::empty();
    if shift {
        f |= NSEventModifierFlags::Shift;
    }
    if cmd {
        f |= NSEventModifierFlags::Command;
    }
    f
}

/// The window point (top-left origin) in AppKit's window coordinates (bottom-left).
fn flip(w: &NSWindow, x: f64, y: f64) -> NSPoint {
    let h = w.contentLayoutRect().size.height.max(w.frame().size.height);
    NSPoint::new(x, h - y)
}

/// One mouse event at window point (x, y); `right` picks the right button, `clicks` the
/// click count for down and up.
pub fn mouse(
    kind: Mouse,
    x: f64,
    y: f64,
    right: bool,
    clicks: i64,
    shift: bool,
    cmd: bool,
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Some(w) = target(mtm) else { return false };
    let t = match (kind, right) {
        (Mouse::Move, _) => NSEventType::MouseMoved,
        (Mouse::Down, false) => NSEventType::LeftMouseDown,
        (Mouse::Up, false) => NSEventType::LeftMouseUp,
        (Mouse::Drag, false) => NSEventType::LeftMouseDragged,
        (Mouse::Down, true) => NSEventType::RightMouseDown,
        (Mouse::Up, true) => NSEventType::RightMouseUp,
        (Mouse::Drag, true) => NSEventType::RightMouseDragged,
    };
    let at = flip(&w, x, y);
    // AppKit's constructor leaves the button number at 0 (left), and GPUI reads the button
    // from it, so right-button events are made as CGEvents, which carry it.
    if right {
        return cg_mouse(mtm, &w, t, at, clicks, shift);
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    let ev = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        t,
        at,
        flags(shift, cmd),
        ts,
        w.windowNumber(),
        None,
        0,
        if matches!(kind, Mouse::Down | Mouse::Up) { clicks.max(1) as isize } else { 0 },
        if kind == Mouse::Down || kind == Mouse::Drag { 1.0 } else { 0.0 },
    );
    let Some(ev) = ev else { return false };
    w.sendEvent(&ev);
    true
}

fn screen_point(mtm: MainThreadMarker, at: NSPoint) -> CGPoint {
    // CG points have a top-left origin on the main screen; AppKit's a bottom-left one. With
    // no window of its own a wrapped event's location reads as the window location.
    let screen_h = NSScreen::mainScreen(mtm).map_or(0.0, |s| s.frame().size.height);
    CGPoint::new(at.x, screen_h - at.y)
}

fn cg_mouse(
    mtm: MainThreadMarker,
    w: &NSWindow,
    t: NSEventType,
    at: NSPoint,
    clicks: i64,
    shift: bool,
) -> bool {
    use core_graphics::event::{CGEventType, CGMouseButton, EventField};
    let Ok(src) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else { return false };
    let ct = match t {
        NSEventType::RightMouseDown => CGEventType::RightMouseDown,
        NSEventType::RightMouseUp => CGEventType::RightMouseUp,
        _ => CGEventType::RightMouseDragged,
    };
    let Ok(e) = CGEvent::new_mouse_event(src, ct, screen_point(mtm, at), CGMouseButton::Right)
    else {
        return false;
    };
    e.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, clicks.max(1));
    if shift {
        e.set_flags(core_graphics::event::CGEventFlags::CGEventFlagShift);
    }
    // SAFETY: both types are the same CoreGraphics CGEventRef.
    let cg: &objc2_core_graphics::CGEvent = unsafe {
        &*(foreign_types::ForeignType::as_ptr(&e) as *const objc2_core_graphics::CGEvent)
    };
    let Some(ev) = NSEvent::eventWithCGEvent(cg) else { return false };
    w.sendEvent(&ev);
    true
}

/// A scroll by (dx, dy) pixels at window point (x, y). AppKit has no constructor for
/// scroll events, so it is made as a CGEvent and wrapped; with no window of its own its
/// location reads as the window location, so the screen point is set to match.
pub fn scroll(x: f64, y: f64, dx: f64, dy: f64, shift: bool) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Some(w) = target(mtm) else { return false };
    let Ok(src) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else { return false };
    let Ok(e) = CGEvent::new_scroll_event(
        src,
        ScrollEventUnit::PIXEL,
        2,
        dy.round() as i32,
        dx.round() as i32,
        0,
    ) else {
        return false;
    };
    let at = flip(&w, x, y);
    let p = screen_point(mtm, at);
    // SAFETY: a valid event made above; CGEventSetLocation only writes its position.
    unsafe {
        CGEventSetLocation(foreign_types::ForeignType::as_ptr(&e).cast::<std::ffi::c_void>(), p)
    };
    if shift {
        e.set_flags(core_graphics::event::CGEventFlags::CGEventFlagShift);
    }
    // SAFETY: both types are the same CoreGraphics CGEventRef.
    let cg: &objc2_core_graphics::CGEvent = unsafe {
        &*(foreign_types::ForeignType::as_ptr(&e) as *const objc2_core_graphics::CGEvent)
    };
    let Some(ev) = NSEvent::eventWithCGEvent(cg) else { return false };
    w.sendEvent(&ev);
    true
}

/// The desk window for `screencapture -l` (main thread only): its number, its frame in
/// points with a top-left origin on the main screen, and its backing scale.
pub fn desk_window() -> Option<(isize, (f64, f64, f64, f64), f64)> {
    let mtm = MainThreadMarker::new()?;
    let w = target(mtm)?;
    let f = w.frame();
    let screen_h = NSScreen::mainScreen(mtm).map_or(0.0, |s| s.frame().size.height);
    let top = screen_h - (f.origin.y + f.size.height);
    Some((w.windowNumber(), (f.origin.x, top, f.size.width, f.size.height), w.backingScaleFactor()))
}
