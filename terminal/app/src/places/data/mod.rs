//! Settings → Data: nothing downloads by itself. Above, a download for one ticker; below, what
//! the store holds, by ticker, and its removal.

mod download;
mod stored;

use gpui::{AnyElement, Context, div, prelude::*, px};
use norsty_proto::params::DataKind;

use super::page::{Page, scroll};

const KINDS: [DataKind; 3] = [DataKind::Bars, DataKind::News, DataKind::Company];

pub fn data(p: &mut Page, cx: &mut Context<Page>) -> AnyElement {
    let (above, below) = (download::download(p, cx), stored::stored(p, cx));
    scroll("data", div().flex().flex_col().gap(px(14.)).child(above).child(below))
}
