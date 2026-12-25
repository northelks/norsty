//! What is pressed, switched and read. Stateless: each takes its value and a callback; the
//! owner keeps the state.

use std::rc::Rc;

use gpui::{App, ClickEvent, Window};

mod badge;
mod button;
mod chip;
mod entry;
mod kbd;
mod progress;
mod segmented;
mod slider;
mod switch;
mod tabs;

pub use badge::*;
pub use button::*;
pub use chip::*;
pub use entry::*;
pub use kbd::*;
pub use progress::*;
pub use segmented::*;
pub use slider::*;
pub use switch::*;
pub use tabs::*;

pub type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub type OnIdx = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

pub type OnF64 = Rc<dyn Fn(&f64, &mut Window, &mut App)>;
