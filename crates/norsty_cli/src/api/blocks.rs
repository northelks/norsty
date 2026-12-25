//! A file of Rust cut into steps a person can read one after another, in the manner of
//! Gherkin: what it is for, the numbers, then given, when and then, each in words with its
//! lines under it. The helpers follow, and what only Rust needs comes last.

use norsty_proto::strategies::{CodeBlock, StepWord};

use StepWord::{And, Given, Intent, Numbers, Rest, Then, When, Where};

/// Steps by a piece of the text they begin at: the file, the text, the word, the title, what
/// it does. One whose text is gone from the file is left out, so no step describes other code.
#[rustfmt::skip]
const NOTES: &[Note] = &[
    ("buy_and_hold", "fn decide", Given, "The yardstick", "Every other strategy is judged against this one: the whole group in equal parts."),
    ("buy_and_hold", "!super::new_year", When, "Once a year", "The first time it has a group, and then on the first trading day of each year. Any other day returns None, which leaves the account alone."),
    ("buy_and_hold", "let weight =", Then, "Equal parts", "One over the number of stocks: with 100 stocks each gets 1% of the capital."),
    ("momentum", "pub const PARAMS", Numbers, "The numbers to turn", "Lookback, skip and top. Turn them here to test a variant without touching the code; write a value back when it should become the usual one."),
    ("momentum", "new_month(today)", When, "Once a month", "Any other day returns None, which leaves the account alone. Deciding daily would trade far more and pay for it in fees."),
    ("momentum", "signals::momentum", And, "The score", "The return over the lookback, ending skip days ago. The newest month is left out because the strongest recent movers tend to give some of it back."),
    ("momentum", "weights::top", And, "The ranking", "Every stock of the group in order, best first. All of them are returned with a reason, so the debugger can show who was left out and why."),
    ("momentum", "let mut choices", Then, "Each stock gets a share and a reason", "Below the top it gets nothing. The words are what the test shows beside every decision."),
    ("momentum", "score <= 0.0", And, "Never buy a faller", "In a falling market the tenth strongest stock may still have fallen. Its part of the capital then stays in cash."),
    ("momentum", "1.0 / self.top as f64", And, "The share", "Each stock taken gets one part of top. Fewer than top taken means the rest waits in cash."),
    ("momentum", "choices.extend", And, "Too young to judge", "A stock without a year of prices is named too, with nothing, so nobody has to wonder where it went."),
    ("first_half_hour", "pub const PARAMS", Numbers, "The numbers to turn", "When in the day it chooses, and how many stocks it takes."),
    ("first_half_hour", "fn sell", Where, "Out before the close", "Every stock held is named with a weight of 0, which sells it. Nothing is kept overnight."),
    ("first_half_hour", "fn risen", Where, "The score", "From yesterday's close to now, so the overnight gap counts as part of the first half hour."),
    ("first_half_hour", "if ahead <= bar", When, "The last chance", "Orders fill in the next bar. When only one bar is left, this is the last close at which a sale can still be sent."),
    ("first_half_hour", "behind < self.after", When, "One choice a day", "Too early returns None, and so does any bar after the choosing one."),
    ("first_half_hour", "let scores", And, "Every stock is scored and ranked", "By how far it has come since the close before."),
    ("first_half_hour", "let choices", Then, "The strongest are held", "One part of the capital each. A stock that fell is not bought, however strong beside the others."),
    ("first_half_hour", "self.held =", And, "What it holds is remembered", "So that it can sell exactly that before the session ends."),
    ("steady_momentum", "pub const PARAMS", Numbers, "The numbers to turn", "They belong to the ranking, which is momentum's own."),
    ("steady_momentum", "functions: Arc<dyn Functions>", Where, "Who is asked", "The strategy does not know whether a model, a kept answer or a stand-in answers. That is what lets a test on history repeat exactly."),
    ("steady_momentum", "fn breadth", Given, "The question is measured by code", "Five whole percents of the group. No date and no stock name goes to the model: it has read the news of these years and could answer from memory."),
    ("steady_momentum", "self.ranking.decide", And, "The ranking is made in code", "Momentum chooses the stocks first, once a month. On any other day there is nothing to ask about."),
    ("steady_momentum", "self.functions.read_market", When, "The function agent is called", "It reads like any Rust call: a Breadth goes in, a Posture comes out. The ? leaves the account alone while there is no answer yet."),
    ("steady_momentum", "posture.stance.share()", Then, "The answer becomes a number", "Full, half or cash are 1, 0.5 and 0. The model never writes a weight itself, so it cannot ask for more than the capital."),
    ("steady_momentum", "choice.weight *= share", And, "Same stocks, less of them", "The ranking stays the code's. The answer only scales what is held, and its reason goes into the log of the decision."),
    ("judged_dips", "pub const PARAMS", Numbers, "The numbers to turn", "How long the table is, and how many of its rows may be bought."),
    ("judged_dips", "fn dip(", Given, "What counts as a dip", "Fell over ten days, rose over the year, still above its 200-day average. The code decides that; the model sees only stocks that passed."),
    ("judged_dips", "fn letter", Where, "Stocks under letters", "A ticker would let the model recall what happened next. A letter leaves it only the figures."),
    ("judged_dips", "new_month(today)", When, "Once a month", "Any other day returns None, which leaves the account alone."),
    ("judged_dips", "let found", And, "The dips of the group are found", "Each stock is measured; those that are no dip drop out here."),
    ("judged_dips", "weights::top(&falls", And, "The deepest first", "The table is cut to as many rows as shown says, so a call stays small and cheap."),
    ("judged_dips", "self.functions.pick_dips", When, "The function agent is called", "Dips in, Picks out. By the time the answer is here it was checked: known letters, no repeats, no more than asked for."),
    ("judged_dips", "pick_dips left it", Then, "Those left are logged too", "Every stock shown to the model appears in the decision, taken or not."),
    ("read_market", "fn manifest", Given, "What it may spend", "The fast model, no tools, a small budget and two retries. The version is part of every kept answer's key: a new prompt needs new answers."),
    ("read_market", "fn prompt", When, "The role", "Fixed text, then the question as JSON. Your own instructions from the Agents section are added after it."),
    ("read_market", "fn check", Then, "A rule the type cannot say", "Cash in a market where most stocks rise is refused, and the model is asked again with the reason."),
    ("read_market", "pub fn golden", And, "The exam", "Cases with a known right answer. norsty lfn golden read_market runs them."),
    ("pick_dips", "fn manifest", Given, "What it may spend", "The fast model, no tools, a small budget and two retries."),
    ("pick_dips", "fn prompt", When, "The role", "What to prefer, what to be wary of, and that picking none is a fine answer."),
    ("pick_dips", "fn check", Then, "Three rules on the answer", "No more picks than asked for, only letters that were shown, each once. A broken rule is asked again with the reason."),
    ("pick_dips", "pub fn golden", And, "The exam", "One steady riser among two crashes on heavy volume: it must take the riser."),
];

type Note = (&'static str, &'static str, StepWord, &'static str, &'static str);

/// The last line of the item or statement that starts on line `at` (both from 0): where its
/// brackets close again.
fn ends(lines: &[&str], at: usize) -> usize {
    let mut depth = 0_i32;
    for (i, line) in lines.iter().enumerate().skip(at) {
        for c in line.chars() {
            match c {
                '{' | '(' | '[' => depth += 1,
                '}' | ')' | ']' => depth -= 1,
                _ => {}
            }
        }
        let done = line.trim_end();
        if depth <= 0 && (done.ends_with([';', '}', ',']) || done.is_empty()) {
            return i;
        }
    }
    lines.len().saturating_sub(1)
}

/// The name of the function declared on `line`.
fn function(line: &str) -> Option<&str> {
    let item = line.trim_start().trim_start_matches("pub ").trim_start_matches("const ");
    item.strip_prefix("fn ")?.split('(').next()
}

/// The words of comment lines that start with `mark`.
fn said(lines: &[&str], mark: &str) -> String {
    let words: Vec<&str> = lines
        .iter()
        .filter_map(|line| line.trim_start().strip_prefix(mark))
        .map(str::trim)
        .collect();
    words.join(" ").replace(['`', '[', ']'], "")
}

/// A block of the lines `from` to `to`, both from 0.
fn block(word: StepWord, title: &str, text: &str, (from, to): (usize, usize)) -> CodeBlock {
    CodeBlock {
        word,
        title: title.to_owned(),
        text: text.to_owned(),
        lines: vec![(from + 1, to + 1)],
    }
}

/// The steps of a function's body: where each begins and what it says. A step begins with a
/// whole statement; a second one inside the same statement begins at its own line.
fn steps<'a>(
    lines: &[&'a str],
    notes: &[(usize, &'a Note)],
    decl: usize,
    end: usize,
) -> Vec<(usize, StepWord, &'a str, &'a str)> {
    let mut starts = Vec::new();
    let mut at = decl + 1;
    while at < end {
        starts.push(at);
        while at < end && lines[at].trim_start().starts_with("//") {
            at += 1;
        }
        at = ends(lines, at) + 1;
    }
    let mut steps: Vec<(usize, StepWord, &str, &str)> = Vec::new();
    for (line, (_, _, word, title, text)) in notes.iter().filter(|n| (decl + 1..end).contains(&n.0))
    {
        let whole = starts.iter().rev().find(|start| *start <= line).copied().unwrap_or(*line);
        let taken = steps.iter().any(|step| step.0 >= whole);
        let own = if lines[line - 1].trim() == "} else {" { line - 1 } else { *line };
        steps.push((if taken { own } else { whole }, *word, title, text));
    }
    if steps.is_empty() {
        // Nobody described this one: its own comments do.
        steps.extend(starts.iter().filter_map(|&start| {
            let title = lines[start].trim_start().strip_prefix("// ")?;
            Some((start, And, title, ""))
        }));
    }
    steps
}

/// The blocks of a function: one, or its declaration and the steps of its body.
fn of_function(
    lines: &[&str],
    notes: &[(usize, &Note)],
    (start, decl, end): (usize, usize, usize),
    name: &str,
) -> Vec<CodeBlock> {
    let own = notes.iter().find(|(line, _)| *line == decl).map(|(_, note)| *note);
    let docs = said(&lines[start..decl], "///");
    let decides = name == "decide";
    let (word, title, text) = match own {
        Some((_, _, word, title, text)) => (*word, *title, *text),
        None if decides => (
            Given,
            "The close of a bar",
            "The strategy sees prices up to now. There is no call that gives a later one.",
        ),
        None if docs.is_empty() => (Rest, name, ""),
        None => (Where, name, docs.as_str()),
    };
    let steps = if decides { steps(lines, notes, decl, end) } else { Vec::new() };
    let first = steps.first().map_or(end, |step| step.0 - 1);
    // Said in words over the lines already.
    let shown = if word == Rest { start } else { decl };
    let mut out = vec![block(word, title, text, (shown, first))];
    if shown > start {
        out.push(block(Rest, "", "", (start, decl - 1)));
    }
    for (i, (from, word, title, text)) in steps.iter().enumerate() {
        let to = steps.get(i + 1).map_or(end, |next| next.0 - 1);
        out.push(block(*word, title, text, (*from, to)));
    }
    out
}

const fn place(word: StepWord) -> u8 {
    match word {
        Intent => 0,
        Numbers => 1,
        Given | When | Then | And | Where => 2,
        Rest => 3,
    }
}

/// `text`, the file of `name`, in the order it is read. Every line that is not empty is in
/// exactly one block.
pub fn blocks(name: &str, text: &str) -> Vec<CodeBlock> {
    let lines: Vec<&str> = text.lines().collect();
    // A copy, such as my_momentum, keeps the notes of what it was copied from, as far as its
    // text is still there.
    let like = NOTES.iter().map(|note| note.0).filter(|noted| name.contains(noted));
    let like = like.max_by_key(|noted| noted.len()).unwrap_or(name);
    let mut notes: Vec<(usize, &Note)> = NOTES
        .iter()
        .filter(|note| note.0 == like)
        .filter_map(|note| Some((lines.iter().position(|line| line.contains(note.1))?, note)))
        .collect();
    notes.sort_by_key(|(line, _)| *line);
    let mut found = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let start = at;
        if lines[at].trim().is_empty() {
            at += 1;
            continue;
        }
        if lines[at].starts_with("//!") {
            while at < lines.len() && lines[at].starts_with("//!") {
                at += 1;
            }
            found.push(block(Intent, name, &said(&lines[start..at], "//!"), (start, at - 1)));
            continue;
        }
        let before = |line: &str| line.starts_with("//") || line.starts_with("#[");
        while at + 1 < lines.len() && before(lines[at].trim_start()) {
            at += 1;
        }
        let decl = at;
        if lines[decl].starts_with("impl") && lines[decl].ends_with('{') || lines[decl] == "}" {
            found.push(block(Rest, "", "", (start, decl)));
            at += 1;
            continue;
        }
        let end = ends(&lines, decl);
        at = end + 1;
        if let Some(function) = function(lines[decl]) {
            found.extend(of_function(&lines, &notes, (start, decl, end), function));
            continue;
        }
        let about = notes.iter().find(|(line, _)| (start..=end).contains(line));
        found.push(match about {
            Some((_, (_, _, word, title, text))) => block(*word, title, text, (start, end)),
            None if lines[decl].starts_with("pub const PARAMS") => {
                block(Numbers, "The numbers to turn", "", (start, end))
            }
            None => block(Rest, "", "", (start, end)),
        });
    }
    let (rest, mut read): (Vec<CodeBlock>, Vec<CodeBlock>) =
        found.into_iter().partition(|block| block.word == Rest);
    read.sort_by_key(|block| place(block.word));
    let rest: Vec<(usize, usize)> = rest.into_iter().flat_map(|block| block.lines).collect();
    if !rest.is_empty() {
        read.push(CodeBlock {
            word: Rest,
            title: "The rest of the file".to_owned(),
            text: "Imports, fields, the constructor and the names. Rust needs them; the idea is above."
                .to_owned(),
            lines: rest,
        });
    }
    read
}
