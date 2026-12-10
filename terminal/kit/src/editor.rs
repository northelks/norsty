//! Opening a file in the user's editor (Settings → Editor, 2026-12-01): Neovim in a small new
//! kitty window, Neovim in a small new Ghostty window, or VS Code. The UI calls it "Edit".
//! Runs off the UI thread and logs what fails.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

/// The editor the Edit buttons open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    NeovimKitty,
    NeovimGhostty,
    VsCode,
}

impl Editor {
    pub const ALL: [Editor; 3] = [Editor::NeovimKitty, Editor::NeovimGhostty, Editor::VsCode];

    /// The key kept in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Editor::NeovimKitty => "nvim-kitty",
            Editor::NeovimGhostty => "nvim-ghostty",
            Editor::VsCode => "vscode",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Editor::NeovimKitty => "Neovim + kitty",
            Editor::NeovimGhostty => "Neovim + Ghostty",
            Editor::VsCode => "VS Code",
        }
    }

    /// Unknown keys (the older `nvim`) open Neovim in kitty.
    pub fn parse(key: &str) -> Editor {
        match key {
            "nvim-kitty" => Editor::NeovimKitty,
            "vscode" | "code" => Editor::VsCode,
            "nvim-ghostty" => Editor::NeovimGhostty,
            _ => Editor::NeovimKitty,
        }
    }
}

static CHOICE: Mutex<Editor> = Mutex::new(Editor::NeovimKitty);

/// Sets the editor the next open uses (from the settings at start and on change).
pub fn set(editor: Editor) {
    match CHOICE.lock() {
        Ok(mut c) => *c = editor,
        Err(e) => eprintln!("editor: the choice was not kept: {e}"),
    }
}

pub fn current() -> Editor {
    CHOICE.lock().map_or(Editor::NeovimKitty, |c| *c)
}

/// The first of `paths` that exists, else the bare name (found on PATH, if at all): an app
/// started from Finder has a short PATH without Homebrew.
fn find(name: &str, paths: &[&str]) -> PathBuf {
    paths.iter().map(PathBuf::from).find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(name))
}

fn nvim() -> PathBuf {
    find("nvim", &["/opt/homebrew/bin/nvim", "/usr/local/bin/nvim", "/usr/bin/nvim"])
}

fn open_now(editor: Editor, path: &str, line: u64) -> std::io::Result<()> {
    let title = Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().to_string());
    let nvim = nvim();
    match editor {
        Editor::NeovimKitty => {
            let kitty = find(
                "kitty",
                &["/Applications/kitty.app/Contents/MacOS/kitty", "/opt/homebrew/bin/kitty"],
            );
            Command::new(kitty)
                .args([
                    "-o",
                    "remember_window_size=no",
                    "-o",
                    "initial_window_width=110c",
                    "-o",
                    "initial_window_height=34c",
                ])
                .args(["-o", "macos_quit_when_last_window_closed=yes", "--title", &title])
                .arg(&nvim)
                .arg(format!("+{line}"))
                .arg(path)
                .spawn()?;
        }
        Editor::NeovimGhostty => {
            Command::new("/usr/bin/open")
                .args([
                    "-na",
                    "Ghostty",
                    "--args",
                    "--window-width=110",
                    "--window-height=34",
                    &format!("--title={title}"),
                    "-e",
                ])
                .arg(&nvim)
                .arg(format!("+{line}"))
                .arg(path)
                .spawn()?;
        }
        Editor::VsCode => {
            let code = find(
                "code",
                &[
                    "/usr/local/bin/code",
                    "/opt/homebrew/bin/code",
                    "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code",
                ],
            );
            let ran = Command::new(code).arg("-g").arg(format!("{path}:{line}")).spawn();
            if ran.is_err() {
                Command::new("/usr/bin/open").args(["-a", "Visual Studio Code", path]).spawn()?;
            }
        }
    }
    Ok(())
}

/// Opens `file` at `line` (1-based) in the chosen editor.
pub fn open(file: &Path, line: u64) {
    let path = file.display().to_string();
    let line = line.max(1);
    let editor = current();
    std::thread::spawn(move || {
        if let Err(error) = open_now(editor, &path, line) {
            eprintln!("editor ({}): {path}:{line}: {error}", editor.label());
        }
    });
}
