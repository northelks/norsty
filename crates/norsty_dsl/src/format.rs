//! The canonical form: one text per program, so an agent's change to a program is a clean
//! diff and two programs that mean the same read the same. Comments stay, each before the
//! node it was written before. Atoms are kept as written.

use crate::syntax::{Node, Sexp};

/// Forms that always open onto their own lines.
const BLOCKS: [&str; 4] = ["strategy", "entry", "exit", "stop"];
/// The widest line a list is kept on.
const WIDTH: usize = 88;
const INDENT: usize = 2;

fn flat(s: &Sexp) -> String {
    match &s.node {
        Node::Atom(a) => a.clone(),
        Node::Str(text) => format!("\"{text}\""),
        Node::List(items) => {
            format!("({})", items.iter().map(flat).collect::<Vec<_>>().join(" "))
        }
    }
}

fn has_comments(s: &Sexp) -> bool {
    !s.comments.is_empty() || s.items().is_some_and(|items| items.iter().any(has_comments))
}

fn write(s: &Sexp, indent: usize, out: &mut String) {
    let pad = " ".repeat(indent);
    for comment in &s.comments {
        out.push_str(&pad);
        out.push_str("; ");
        out.push_str(comment);
        out.push('\n');
    }
    out.push_str(&pad);
    write_node(s, indent, out);
}

/// The node itself, starting where the cursor is (its indent already written).
fn write_node(s: &Sexp, indent: usize, out: &mut String) {
    let Some(items) = s.items() else {
        out.push_str(&flat(s));
        return;
    };
    let one_line = flat(s);
    let block = s.head().is_some_and(|h| BLOCKS.contains(&h));
    let inner_comments = items.iter().any(has_comments);
    if !block && !inner_comments && indent + one_line.len() <= WIDTH {
        out.push_str(&one_line);
        return;
    }
    // The head and the leading atoms stay on the first line; every list after goes on its
    // own line, one step in.
    let lead = items.iter().take_while(|i| i.items().is_none() && i.comments.is_empty()).count();
    out.push('(');
    out.push_str(&items[..lead].iter().map(flat).collect::<Vec<_>>().join(" "));
    for item in &items[lead..] {
        out.push('\n');
        write(item, indent + INDENT, out);
    }
    out.push(')');
}

/// The canonical text of a read program, ending with a newline.
#[must_use]
pub fn format(s: &Sexp) -> String {
    let mut out = String::new();
    write(s, 0, &mut out);
    out.push('\n');
    out
}
