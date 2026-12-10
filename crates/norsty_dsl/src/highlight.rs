//! Highlighting for a terminal (`norsty dsl show`): the form words, operators, numbers and
//! ranges, column kinds, strings and comments in their own colours (ANSI). The Terminal's
//! reader window colours the same classes ([`Class`]).

/// What a piece of program text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// A list's head: `entry`, `col`, `>`.
    Head,
    /// A form that frames a program: `strategy`, `entry`, `exit`, `stop`, `risk`, `chart`.
    Block,
    Number,
    /// `X` or `O`.
    Kind,
    Word,
    Str,
    Comment,
    Paren,
    Space,
}

impl Class {
    /// The class's name, for a reader that colours it (the Terminal's window).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Block => "block",
            Self::Number => "number",
            Self::Kind => "kind",
            Self::Word => "word",
            Self::Str => "str",
            Self::Comment => "comment",
            Self::Paren => "paren",
            Self::Space => "space",
        }
    }
}

const BLOCKS: [&str; 7] = ["strategy", "entry", "exit", "stop", "risk", "chart", "when"];

/// The text cut into classed pieces, in order; joined, they give the text back.
#[must_use]
pub fn pieces(text: &str) -> Vec<(Class, &str)> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut after_open = false;
    while let Some(c) = rest.chars().next() {
        let (class, len) = match c {
            '(' | ')' => (Class::Paren, 1),
            ';' => (Class::Comment, rest.find('\n').unwrap_or(rest.len())),
            '"' => (Class::Str, rest[1..].find('"').map_or(rest.len(), |i| i + 2)),
            c if c.is_whitespace() => {
                (Class::Space, rest.find(|c: char| !c.is_whitespace()).unwrap_or(rest.len()))
            }
            _ => {
                let len = rest
                    .find(|c: char| c.is_whitespace() || "();\"".contains(c))
                    .unwrap_or(rest.len());
                let word = &rest[..len];
                let class = if after_open {
                    if BLOCKS.contains(&word) { Class::Block } else { Class::Head }
                } else if word == "X" || word == "O" {
                    Class::Kind
                } else if word.starts_with(|c: char| c.is_ascii_digit() || c == '-')
                    && word.len() > 1
                    || word.chars().all(|c| c.is_ascii_digit())
                {
                    Class::Number
                } else {
                    Class::Word
                };
                (class, len)
            }
        };
        let len = len.max(c.len_utf8());
        if class != Class::Space {
            after_open = c == '(';
        }
        out.push((class, &rest[..len]));
        rest = &rest[len..];
    }
    out
}

/// The text with ANSI colours.
#[must_use]
pub fn ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for (class, piece) in pieces(text) {
        let code = match class {
            Class::Block => "1;38;5;208",
            Class::Head => "38;5;215",
            Class::Number => "38;5;117",
            Class::Kind => "1;38;5;177",
            Class::Str => "38;5;114",
            Class::Comment => "3;38;5;244",
            Class::Paren => "38;5;240",
            Class::Word | Class::Space => "",
        };
        if code.is_empty() {
            out.push_str(piece);
        } else {
            out.push_str(&format!("\x1b[{code}m{piece}\x1b[0m"));
        }
    }
    out
}
