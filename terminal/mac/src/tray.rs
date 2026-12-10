//! The menu-bar item (plan 3.6), the only unsafe AppKit code of the terminal. Open, the
//! open positions (most profitable first, a click opens the symbol), "Orders · N" with a
//! submenu of plain lines, Quit. No data status, no update buttons, no agents: an agent
//! waiting for approval comes as a notification. The icon is Norsty's own tray icon from
//! the Flutter Terminal (`assets/tray/`), white, with a small dot at its top right while
//! something waits for the user. Both are plain images, not templates: in a GPUI process a
//! template image comes out black in the menu bar whatever the tint or appearance.

use std::cell::RefCell;
use std::sync::Mutex;

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSData, NSSize, NSString};

/// The tray icon at 2x (24 x 36 px for 12 x 18 pt, cropped to the glyph so the highlight stays narrow); macOS scales it for 1x and 3x screens.
const ICON: &[u8] = include_bytes!("../../assets/tray/tray_36.png");
/// The same glyph with the attention dot (34 x 36 px).
const ICON_ATTENTION: &[u8] = include_bytes!("../../assets/tray/tray_36_attention.png");

static CLICKS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "NtTrayTarget"]
    #[thread_kind = MainThreadOnly]
    struct Target;

    impl Target {
        #[unsafe(method(pick:))]
        fn pick(&self, sender: &NSMenuItem) {
            if let Ok(mut v) = CLICKS.lock() {
                v.push(sender.tag());
            }
        }
    }
);

pub const OPEN: isize = 1;
pub const QUIT: isize = 2;
pub const POSITION: isize = 100;

pub struct Tray {
    item: Retained<NSStatusItem>,
    white: Option<Retained<NSImage>>,
    attention: Option<Retained<NSImage>>,
    target: Retained<Target>,
    mtm: MainThreadMarker,
    last: RefCell<String>,
}

/// Clicks since the last call (tags above).
pub fn take_clicks() -> Vec<isize> {
    CLICKS.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

/// A 2x tray icon at half its pixel size in points, drawn in its own colours.
fn icon(png: &[u8]) -> Option<Retained<NSImage>> {
    let data = NSData::with_bytes(png);
    let image = NSImage::initWithData(NSImage::alloc(), &data)?;
    let pixels = image.size();
    image.setSize(NSSize::new(pixels.width / 2.0, pixels.height / 2.0));
    Some(image)
}

fn item(
    title: &str,
    tag: isize,
    action: Option<Sel>,
    target: &Target,
    key: &str,
    mtm: MainThreadMarker,
) -> Retained<NSMenuItem> {
    let t = NSString::from_str(title);
    let k = NSString::from_str(key);
    let it = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &t, action, &k)
    };
    it.setTag(tag);
    if action.is_some() {
        unsafe { it.setTarget(Some(target)) };
    }
    it
}

impl Tray {
    /// Must run on the main thread (GPUI's App callbacks do).
    pub fn new() -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let bar = NSStatusBar::systemStatusBar();
        let item = bar.statusItemWithLength(NSVariableStatusItemLength);
        let white = icon(ICON);
        let attention = icon(ICON_ATTENTION);
        if white.is_none()
            && let Some(b) = item.button(mtm)
        {
            b.setTitle(&NSString::from_str("N"));
        }
        let target: Retained<Target> = unsafe { msg_send![Target::alloc(mtm), init] };
        let t = Self { item, white, attention, target, mtm, last: RefCell::new(String::new()) };
        t.update(&[], 0.0);
        Some(t)
    }

    /// Rebuild the menu when its content changed: the open positions as (symbol, text) and
    /// their total P/L. The icon has its dot while any position is open (2026-11-30: the
    /// tray shows positions only).
    pub fn update(&self, positions: &[(String, String)], total: f64) {
        let key = format!("{positions:?}{total:.0}");
        if *self.last.borrow() == key {
            return;
        }
        *self.last.borrow_mut() = key;
        let mtm = self.mtm;
        if let Some(b) = self.item.button(mtm) {
            let image = if positions.is_empty() { &self.white } else { &self.attention };
            if image.is_some() {
                b.setImage(image.as_deref());
            }
        }
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let pick = Some(sel!(pick:));
        menu.addItem(&item("Open Norsty Terminal", OPEN, pick, &self.target, "o", mtm));
        if positions.is_empty() {
            let none = item("No positions", 0, None, &self.target, "", mtm);
            none.setEnabled(false);
            menu.addItem(&none);
        } else {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            for (i, (_, text)) in positions.iter().enumerate() {
                menu.addItem(&item(text, POSITION + i as isize, pick, &self.target, "", mtm));
            }
            let tot = item(
                &format!("Total   {}{:.0}", if total >= 0.0 { "+$" } else { "−$" }, total.abs()),
                0,
                None,
                &self.target,
                "",
                mtm,
            );
            tot.setEnabled(false);
            menu.addItem(&tot);
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        menu.addItem(&item("Quit Norsty Terminal", QUIT, pick, &self.target, "q", mtm));
        self.item.setMenu(Some(&menu));
    }
}
