//! S-expressions with their places in the text: the reader turns a program into a tree of
//! lists, atoms and strings, each with its line and column, and keeps the comments that
//! stand before a node, so the formatter can put them back.

use serde::Serialize;

/// A place in the text: line and column from 1, and the byte range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Span {
    pub line: u32,
    pub column: u32,
    pub start: usize,
    pub end: usize,
}

/// What a node is.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    List(Vec<Sexp>),
    /// A word, a number, an operator or a range such as `4..8`.
    Atom(String),
    /// A double-quoted string, without its quotes.
    Str(String),
}

/// A node with its place and the comments written on the lines before it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sexp {
    pub node: Node,
    pub span: Span,
    pub comments: Vec<String>,
}

impl Sexp {
    /// The head word of a list: `entry` of `(entry long ...)`.
    #[must_use]
    pub fn head(&self) -> Option<&str> {
        match &self.node {
            Node::List(items) => items.first().and_then(Sexp::atom),
            Node::Atom(_) | Node::Str(_) => None,
        }
    }

    #[must_use]
    pub fn atom(&self) -> Option<&str> {
        match &self.node {
            Node::Atom(a) => Some(a),
            Node::List(_) | Node::Str(_) => None,
        }
    }

    #[must_use]
    pub fn items(&self) -> Option<&[Sexp]> {
        match &self.node {
            Node::List(items) => Some(items),
            Node::Atom(_) | Node::Str(_) => None,
        }
    }
}

/// A reading error: where and what.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize)]
#[error("{}:{} {message}", span.line, span.column)]
pub struct SyntaxError {
    pub span: Span,
    pub message: String,
}

/// Programs are small; a deeper tree is a mistake or an attack on the reader's stack.
const MAX_DEPTH: usize = 64;

struct Reader<'a> {
    text: &'a str,
    at: usize,
    line: u32,
    column: u32,
}

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }

    fn here(&self) -> Span {
        Span { line: self.line, column: self.column, start: self.at, end: self.at }
    }

    fn error(span: Span, message: impl Into<String>) -> SyntaxError {
        SyntaxError { span, message: message.into() }
    }

    /// Skips space and collects the comments on the way.
    fn trivia(&mut self) -> Vec<String> {
        let mut comments = Vec::new();
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.bump();
            } else if c == ';' {
                let start = self.at;
                while self.peek().is_some_and(|c| c != '\n') {
                    self.bump();
                }
                comments.push(self.text[start..self.at].trim_start_matches(';').trim().to_owned());
            } else {
                break;
            }
        }
        comments
    }

    fn node(&mut self, depth: usize) -> Result<Sexp, SyntaxError> {
        let comments = self.trivia();
        let start = self.here();
        match self.peek() {
            None => Err(Self::error(start, "the program ends where a form should start")),
            Some(')') => Err(Self::error(start, "a ')' with no '(' before it")),
            Some('(') => {
                if depth >= MAX_DEPTH {
                    return Err(Self::error(start, format!("lists nest deeper than {MAX_DEPTH}")));
                }
                self.bump();
                let mut items: Vec<Sexp> = Vec::new();
                let mut trailing = Vec::new();
                loop {
                    let before = self.trivia();
                    match self.peek() {
                        None => {
                            return Err(Self::error(start, "this '(' is never closed"));
                        }
                        Some(')') => {
                            self.bump();
                            // A comment before a ')' goes before the list's last node, so none
                            // is lost (the formatter writes comments before nodes only).
                            match items.last_mut() {
                                Some(last) => last.comments.extend(before),
                                None => trailing.extend(before),
                            }
                            break;
                        }
                        Some(_) => {
                            let mut item = self.node(depth + 1)?;
                            if !before.is_empty() {
                                let mut all = before;
                                all.append(&mut item.comments);
                                item.comments = all;
                            }
                            items.push(item);
                        }
                    }
                }
                let mut comments = comments;
                comments.extend(trailing);
                Ok(Sexp { node: Node::List(items), span: self.close(start), comments })
            }
            Some('"') => {
                self.bump();
                let from = self.at;
                loop {
                    match self.bump() {
                        None | Some('\n') => {
                            return Err(Self::error(start, "this string is never closed"));
                        }
                        Some('"') => break,
                        Some(_) => {}
                    }
                }
                let text = self.text[from..self.at - 1].to_owned();
                Ok(Sexp { node: Node::Str(text), span: self.close(start), comments })
            }
            Some(_) => {
                while self.peek().is_some_and(|c| !c.is_whitespace() && !"();\"".contains(c)) {
                    self.bump();
                }
                let word = self.text[start.start..self.at].to_owned();
                Ok(Sexp { node: Node::Atom(word), span: self.close(start), comments })
            }
        }
    }

    fn close(&self, start: Span) -> Span {
        Span { line: start.line, column: start.column, start: start.start, end: self.at }
    }
}

/// Reads one program: exactly one top-level form.
pub fn read(text: &str) -> Result<Sexp, SyntaxError> {
    let mut reader = Reader { text, at: 0, line: 1, column: 1 };
    let form = reader.node(0)?;
    let trailing = reader.trivia();
    if reader.peek().is_some() {
        let span = reader.here();
        return Err(Reader::error(span, "text after the program's closing ')'"));
    }
    // Comments after the last form are kept on it, so formatting loses none.
    let mut form = form;
    form.comments.extend(trailing);
    Ok(form)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lists_atoms_strings_and_places() {
        let s = read("; a note\n(strategy \"t\"\n  (entry long))").unwrap();
        assert_eq!(s.head(), Some("strategy"));
        assert_eq!(s.comments, vec!["a note".to_owned()]);
        let items = s.items().unwrap();
        assert_eq!(items[1].node, Node::Str("t".into()));
        assert_eq!((items[2].span.line, items[2].span.column), (3, 3));
    }

    #[test]
    fn says_where_a_list_is_left_open() {
        let e = read("(a (b c)").unwrap_err();
        assert_eq!((e.span.line, e.span.column), (1, 1));
        assert!(e.message.contains("never closed"));
        assert!(read("(a) b").unwrap_err().message.contains("after"));
        assert!(read(")").unwrap_err().message.contains("no '('"));
    }

    #[test]
    fn a_deep_tree_is_refused_not_overflowed() {
        let deep = "(".repeat(10_000);
        assert!(read(&deep).unwrap_err().message.contains("deeper"));
    }
}
