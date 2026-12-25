//! A talk with Claude about one strategy, through the `claude` program on the user's own
//! subscription, and the build of what it changed. Each strategy has its own talk, kept in
//! `~/.norsty/talks` and taken up again in the next launch.
//!
//! Claude works in the folder of the user's own strategies and cannot leave it: `--restricted`
//! takes away commands and the network and holds its file tools inside, so neither the keys
//! nor the user's data are within reach. What it changes shows in the talk line by line, and
//! nothing of it runs before the user builds it. A built-in strategy is only talked about: its
//! code goes along with the question and there are no tools.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use norsty_proto::strategies::CodeFile;

use crate::data::paths;

/// The lines a talk keeps.
const KEPT: usize = 600;
/// The lines shown of one change.
const CHANGE: usize = 24;

/// Who or what a line is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Said {
    You,
    Claude,
    /// What Claude looks at or changes.
    Tool,
    Removed,
    Added,
    /// The Terminal's own word.
    Note,
    Trouble,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Line {
    pub said: Said,
    pub text: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    session: Option<String>,
    /// The folder the session was held in: the program finds it again only from there.
    #[serde(default)]
    folder: PathBuf,
    lines: Vec<Line>,
    usd: f64,
}

/// What runs for the talk now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Claude,
    Build,
}

struct Running {
    job: Job,
    child: Child,
    rx: Receiver<String>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // It may have ended by itself; then there is nothing to stop.
        drop(self.child.kill());
        drop(self.child.wait());
    }
}

pub struct Talk {
    path: PathBuf,
    kept: Kept,
    running: Option<Running>,
    /// The strategy's files as they were before Claude's last turn.
    before: Vec<(PathBuf, String)>,
    /// The last build failed; its errors stand from this line on.
    broken: Option<usize>,
}

/// Sends the lines of `from` until it ends.
fn read(from: impl Read + Send + 'static, to: Sender<String>) {
    std::thread::spawn(move || {
        for line in BufReader::new(from).lines().map_while(Result::ok) {
            if to.send(line).is_err() {
                break;
            }
        }
    });
}

/// The words every talk starts with.
const MANNER: &str = "The person reads you in a narrow terminal: answer briefly, in plain text \
without markdown, in the language they write in. A strategy sees only its View of the past; never \
give it a way to read later bars. Say what a change is meant to do and that only a test on history \
can tell whether it helps; every test counts as another try.";

/// What a talk is about.
#[derive(Debug, Clone, Copy)]
pub enum About<'a> {
    /// The user's own strategy, a file in this folder.
    Own(&'a Path),
    /// A strategy that came with Norsty: its files, which stay as they are.
    BuiltIn(&'a [CodeFile]),
}

fn role(strategy: &str, about: About<'_>) -> String {
    match about {
        About::Own(_) => format!(
            "You help with one trading strategy, {strategy}, inside Norsty Terminal. Its code is \
src/{strategy}.rs, a file of the person's own cargo package; other files in src are their other \
strategies. reference/ holds the code it is written against, to read only: strategy.rs (the trait), \
view.rs (what it sees), prelude.rs, weights.rs, signals.rs and the strategies that come with Norsty. \
Work only on this strategy. src/main.rs is generated. You can read and edit files here and cannot \
run commands: the person presses Build, which compiles your change and shows you the errors if they \
send them. Its numbers stand in PARAMS as Param::new(\"name\", usual, (least, most, step), \
\"what\"): keep that form, the Terminal's fields read and write it, and add a number there rather \
than as a constant in the code. {MANNER}"
        ),
        About::BuiltIn(files) => {
            let code: Vec<String> =
                files.iter().map(|f| format!("{}:\n{}", f.path, f.text)).collect();
            format!(
                "You answer questions about one trading strategy, {strategy}, inside Norsty \
Terminal. It came with Norsty and its file is not changed. When the person wants a change, say \
what you would change and tell them to press Make a copy, which gives them a strategy of their own \
that you can edit. You have no tools. {MANNER} Its code:\n\n{}",
                code.join("\n\n")
            )
        }
    }
}

/// The lines of a change, each with its mark, the longest ones cut.
fn change(text: &str, said: Said, out: &mut Vec<Line>) {
    let lines: Vec<&str> = text.lines().collect();
    out.extend(lines.iter().take(CHANGE).map(|line| Line { said, text: (*line).to_owned() }));
    if lines.len() > CHANGE {
        let more = lines.len() - CHANGE;
        out.push(Line { said, text: format!("… {more} more lines") });
    }
}

/// What one message of the program says, as lines.
fn told(message: &Value) -> Vec<Line> {
    let mut out = Vec::new();
    let parts = message["message"]["content"].as_array().map(Vec::as_slice).unwrap_or_default();
    for part in parts {
        let text = |name: &str| part["input"][name].as_str().unwrap_or_default();
        match part["type"].as_str() {
            Some("text") => {
                let words = part["text"].as_str().unwrap_or_default().trim();
                if message["type"] == "assistant" && !words.is_empty() {
                    out.push(Line { said: Said::Claude, text: words.to_owned() });
                }
            }
            Some("tool_use") => {
                let name = part["name"].as_str().unwrap_or_default();
                let on =
                    ["file_path", "path", "pattern"].map(text).into_iter().find(|s| !s.is_empty());
                let on = on.unwrap_or_default();
                let short = on.rsplit_once("/strategies/").map_or(on, |(_, inside)| inside);
                out.push(Line {
                    said: Said::Tool,
                    text: format!("{} {short}", name.to_lowercase()),
                });
                change(text("old_string"), Said::Removed, &mut out);
                change(text("new_string"), Said::Added, &mut out);
                change(text("content"), Said::Added, &mut out);
            }
            Some("tool_result") if part["is_error"] == true => {
                let why = part["content"].as_str().unwrap_or("it did not work");
                out.push(Line {
                    said: Said::Trouble,
                    text: why.lines().next().unwrap_or_default().to_owned(),
                });
            }
            _ => {}
        }
    }
    out
}

impl Talk {
    pub fn open(strategy: &str) -> Self {
        let path = paths::home().join("talks").join(format!("{strategy}.json"));
        let kept = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { path, kept, running: None, before: Vec::new(), broken: None }
    }

    pub fn lines(&self) -> &[Line] {
        &self.kept.lines
    }

    pub const fn usd(&self) -> f64 {
        self.kept.usd
    }

    pub fn job(&self) -> Option<Job> {
        self.running.as_ref().map(|running| running.job)
    }

    fn say(&mut self, said: Said, text: impl Into<String>) {
        self.kept.lines.push(Line { said, text: text.into() });
        let over = self.kept.lines.len().saturating_sub(KEPT);
        self.kept.lines.drain(..over);
        self.broken = self.broken.map(|at| at.saturating_sub(over));
    }

    fn save(&self) {
        let written = self
            .path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&self.path, serde_json::to_vec(&self.kept)?));
        if let Err(e) = written {
            eprintln!("the talk was not kept: {e}");
        }
    }

    fn start(&mut self, job: Job, mut command: Command, input: Option<&str>) {
        command
            .env("PATH", paths::programs())
            // A Terminal started from inside a Claude session must not look like a part of it.
            .env_remove("CLAUDECODE")
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => return self.say(Said::Trouble, format!("it did not start: {e}")),
        };
        if let (Some(mut to), Some(words)) = (child.stdin.take(), input)
            && let Err(e) = to.write_all(words.as_bytes())
        {
            self.say(Said::Trouble, format!("the question was not sent: {e}"));
        }
        let (tx, rx) = channel();
        if let Some(out) = child.stdout.take() {
            read(out, tx.clone());
        }
        if let Some(errors) = child.stderr.take() {
            read(errors, tx);
        }
        self.running = Some(Running { job, child, rx });
    }

    /// Asks Claude `words` about `strategy`.
    pub fn ask(&mut self, strategy: &str, words: &str, about: About<'_>) {
        if self.running.is_some() || words.trim().is_empty() {
            return;
        }
        self.say(Said::You, words.trim());
        let Some(claude) = paths::program("claude") else {
            return self.say(
                Said::Trouble,
                "the claude program is not on this Mac: install Claude Code and log in",
            );
        };
        let (folder, tools, file) = match about {
            About::Own(folder) => (
                folder.to_owned(),
                "Read,Edit,Write,Grep,Glob",
                Some(folder.join("src").join(format!("{strategy}.rs"))),
            ),
            About::BuiltIn(_) => (paths::home().join("talks"), "", None),
        };
        self.before = file
            .into_iter()
            .filter_map(|path| Some((path.clone(), std::fs::read_to_string(path).ok()?)))
            .collect();
        if let Err(e) = std::fs::create_dir_all(&folder) {
            return self.say(Said::Trouble, format!("{}: {e}", folder.display()));
        }
        let mut command = Command::new(claude);
        command.current_dir(&folder).args([
            "-p",
            "--output-format",
            "stream-json",
            "--verbose",
            "--restricted",
            "--strict-mcp-config",
            "--permission-mode",
            "acceptEdits",
            "--tools",
            tools,
            "--append-system-prompt",
            &role(strategy, about),
        ]);
        if self.kept.folder != folder {
            self.kept.session = None;
            self.kept.folder = folder;
        }
        if let Some(session) = &self.kept.session {
            command.args(["--resume", session]);
        }
        self.start(Job::Claude, command, Some(words));
        self.save();
    }

    /// Builds the user's own strategies; once built, the Terminal runs them.
    pub fn build(&mut self) {
        if self.running.is_some() {
            return;
        }
        self.broken = None;
        if paths::program("cargo").is_none() {
            return self
                .say(Said::Trouble, "cargo is not on this Mac: install Rust from rustup.rs");
        }
        self.say(Said::Tool, "norsty strategy build · the first one takes a few minutes");
        let mut command = crate::hub::norsty();
        command.args(["strategy", "build"]).env("CARGO_TERM_COLOR", "never");
        self.start(Job::Build, command, None);
    }

    pub fn stop(&mut self) {
        if self.running.take().is_some() {
            self.say(Said::Note, "stopped");
            self.save();
        }
    }

    /// Forgets the talk; the next question starts a new one.
    pub fn clear(&mut self) {
        self.running = None;
        self.broken = None;
        self.kept = Kept::default();
        self.save();
    }

    /// The errors of the last build, when it failed.
    pub fn errors(&self) -> Option<String> {
        let from = self.broken?;
        let lines = self.kept.lines.get(from..)?;
        let text: Vec<&str> =
            lines.iter().filter(|l| l.said == Said::Trouble).map(|l| l.text.as_str()).collect();
        (!text.is_empty()).then(|| text.join("\n"))
    }

    /// Whether Claude's last turn changed the strategy's files.
    pub fn changed(&self) -> bool {
        self.running.is_none()
            && self
                .before
                .iter()
                .any(|(path, text)| std::fs::read_to_string(path).is_ok_and(|now| now != *text))
    }

    /// Puts the strategy's files back as they were before Claude's last turn.
    pub fn undo(&mut self) {
        for (path, text) in std::mem::take(&mut self.before) {
            match std::fs::write(&path, text) {
                Ok(()) => {}
                Err(e) => self.say(Said::Trouble, format!("{} stays: {e}", path.display())),
            }
        }
        self.say(Said::Note, "the strategy's files are as they were before the last answer");
        self.save();
    }

    /// Takes in what came since the last look; the job that ended with it, if one did.
    pub fn look(&mut self) -> Option<Job> {
        let running = self.running.as_ref()?;
        let job = running.job;
        let mut came = Vec::new();
        let ended = loop {
            match running.rx.try_recv() {
                Ok(line) => came.push(line),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        for line in came {
            match job {
                Job::Claude => self.heard(&line),
                Job::Build => self.built(&line),
            }
        }
        if !ended {
            return None;
        }
        let good =
            self.running.take().and_then(|mut r| r.child.wait().ok()).is_some_and(|s| s.success());
        if job == Job::Build {
            if good {
                crate::feed::restart_server();
                self.broken = None;
                self.say(Said::Note, "built: the Terminal and norsty run this code");
            } else {
                self.say(Said::Note, "it does not build: nothing changed in what runs");
            }
        }
        self.save();
        Some(job)
    }

    fn heard(&mut self, line: &str) {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            if !line.trim().is_empty() {
                self.say(Said::Trouble, line);
            }
            return;
        };
        if let Some(session) = message["session_id"].as_str() {
            self.kept.session = Some(session.to_owned());
        }
        for line in told(&message) {
            self.say(line.said, line.text);
        }
        if message["type"] == "result" {
            self.kept.usd += message["total_cost_usd"].as_f64().unwrap_or_default();
            if message["is_error"] == true {
                let why = message["result"].as_str().unwrap_or("the answer did not come");
                self.say(Said::Trouble, why);
            }
        }
    }

    /// Of the compiler's words only the errors and the end are worth a line.
    fn built(&mut self, line: &str) {
        let start = line.trim_start();
        if start.starts_with("Compiling") || start.starts_with("Finished") {
            self.say(Said::Note, start);
        } else if start.starts_with("error") || start.starts_with("Error") {
            let at = self.kept.lines.len();
            self.broken.get_or_insert(at);
            self.say(Said::Trouble, line);
        } else if self.broken.is_some() && !start.is_empty() {
            self.say(Said::Trouble, line);
        }
    }
}
