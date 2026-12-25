//! The few styles of what the commands print for a person: bold white for what is looked for,
//! orange for names and words of Norsty, both for a title, grey for the rest. Colour goes only
//! to a terminal; `NO_COLOR` turns it off and `CLICOLOR_FORCE` keeps it in a pipe.

use std::io::IsTerminal;
use std::sync::LazyLock;

use clap::builder::styling::{AnsiColor, Color, Style, Styles};

const ORANGE: Color = Color::Ansi256(clap::builder::styling::Ansi256Color(215));

/// `--help` in the same colours.
pub const HELP: Styles = Styles::styled()
    .header(Style::new().bold().fg_color(Some(ORANGE)))
    .usage(Style::new().bold().fg_color(Some(ORANGE)))
    .literal(Style::new().bold())
    .placeholder(Style::new().fg_color(Some(Color::Ansi(AnsiColor::BrightBlack))));

static COLOURED: LazyLock<bool> = LazyLock::new(|| {
    let set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    set("CLICOLOR_FORCE") || (!set("NO_COLOR") && std::io::stdout().is_terminal())
});

fn paint(style: Style, text: &str) -> String {
    if *COLOURED { format!("{style}{text}{style:#}") } else { text.to_owned() }
}

/// What the reader came for. Pad `text` before it is painted: a style has no width.
pub fn strong(text: &str) -> String {
    paint(Style::new().bold(), text)
}

/// A name or a word of Norsty.
pub fn accent(text: &str) -> String {
    paint(Style::new().fg_color(Some(ORANGE)), text)
}

/// The title of an answer.
pub fn title(text: &str) -> String {
    paint(Style::new().bold().fg_color(Some(ORANGE)), text)
}

/// What is there to be complete.
pub fn quiet(text: &str) -> String {
    paint(Style::new().fg_color(Some(Color::Ansi(AnsiColor::BrightBlack))), text)
}
