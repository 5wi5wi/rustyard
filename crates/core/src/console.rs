//! What a package manager prints while Rustyard runs it for the window: the
//! lines a terminal would show, and the progress and questions in them.
//!
//! Package managers draw their progress bars only for a terminal, so on macOS
//! and Linux the command gets a pseudo-terminal of its own. That terminal
//! controls nothing: `sudo` stops with an error instead of waiting for a
//! password nobody can type, and anything that reads an answer reads the end
//! of its input.

use crate::pkgmgr::{CommandLine, nothing_newer};
use crate::{Result, bail};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Lines kept from one command; older ones drop off the top.
const KEEP: usize = 2000;
/// The size the command is told its terminal has. Homebrew draws a download
/// line for at most as many downloads as the terminal has rows.
#[cfg(unix)]
const ROWS: u16 = 24;
#[cfg(unix)]
const COLUMNS: u16 = 100;
/// How often the caller hears about new output at most.
const THROTTLE: Duration = Duration::from_millis(100);
/// How long output may still come after the command ended. Something it
/// started can keep the terminal open longer than that.
const GRACE: Duration = Duration::from_millis(500);

/// Something the command waits for that Rustyard cannot give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Administrator rights, as `sudo` asks a password for.
    Admin,
    /// An answer to a question, as a `[y/N]` prompt.
    Answer,
}

impl Need {
    /// What to do about it. `asked`: a dialog asked for the password, so it
    /// was cancelled or wrong.
    pub fn sentence(self, asked: bool) -> &'static str {
        match self {
            Need::Admin if asked => {
                "It did not get your administrator password. Try again and enter it in the dialog, or run the command in a terminal."
            }
            Need::Admin => {
                "It needs an administrator password, which Rustyard cannot type for it. Run the command in a terminal."
            }
            Need::Answer => "It asks a question Rustyard cannot answer for you. Run the command in a terminal.",
        }
    }
}

/// What the command has printed so far.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Output {
    /// Every line, as the terminal shows it now, oldest first.
    pub lines: Vec<String>,
    /// How far along it says it is, from 0 to 1, when it says.
    pub fraction: Option<f32>,
    /// What it is doing now: its latest line, without spinners and bars.
    pub step: String,
    pub needs: Option<Need>,
}

impl Output {
    /// What to show before the command has printed anything.
    fn starting(cmd: &CommandLine) -> Self {
        let step = if cmd.asks_in_dialog() {
            "Waiting for your approval in the system's password dialog".to_string()
        } else {
            format!("Starting {}", cmd.display())
        };
        Output {
            step,
            ..Output::default()
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Escape {
    #[default]
    None,
    /// After ESC.
    Esc,
    /// In a control sequence, `ESC [`.
    Csi,
    /// In an operating system command, `ESC ]`, until BEL or `ESC \`.
    Osc,
    OscEsc,
    /// `ESC (` and the like take one more character.
    Charset,
}

/// The terminal's text, rebuilt from raw output. Knows what progress bars
/// use: carriage returns, moving the cursor up and down, clearing lines.
/// Colours and other sequences are dropped.
#[derive(Debug, Default)]
pub struct Screen {
    lines: Vec<Vec<char>>,
    row: usize,
    col: usize,
    escape: Escape,
    params: String,
    /// The start of a character cut off at the end of the last read.
    partial: Vec<u8>,
}

impl Screen {
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut buf = std::mem::take(&mut self.partial);
        buf.extend_from_slice(bytes);
        let mut rest = buf.as_slice();
        loop {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    s.chars().for_each(|c| self.put(c));
                    break;
                }
                Err(e) => {
                    let (good, bad) = rest.split_at(e.valid_up_to());
                    std::str::from_utf8(good)
                        .unwrap_or_default()
                        .chars()
                        .for_each(|c| self.put(c));
                    match e.error_len() {
                        Some(n) => {
                            self.put(char::REPLACEMENT_CHARACTER);
                            rest = &bad[n..];
                        }
                        None => {
                            self.partial = bad.to_vec();
                            break;
                        }
                    }
                }
            }
        }
    }

    fn put(&mut self, c: char) {
        match self.escape {
            Escape::None => {}
            Escape::Esc => {
                self.escape = match c {
                    '[' => {
                        self.params.clear();
                        Escape::Csi
                    }
                    ']' => Escape::Osc,
                    '(' | ')' | '*' | '+' => Escape::Charset,
                    _ => Escape::None,
                };
                return;
            }
            Escape::Csi => {
                if ('\x40'..='\x7e').contains(&c) {
                    self.escape = Escape::None;
                    let params = std::mem::take(&mut self.params);
                    self.control(c, &params);
                } else {
                    self.params.push(c);
                }
                return;
            }
            Escape::Osc => {
                self.escape = match c {
                    '\x07' => Escape::None,
                    '\x1b' => Escape::OscEsc,
                    _ => Escape::Osc,
                };
                return;
            }
            Escape::OscEsc | Escape::Charset => {
                self.escape = Escape::None;
                return;
            }
        }
        match c {
            '\x1b' => self.escape = Escape::Esc,
            '\n' => self.down(1),
            '\r' => self.col = 0,
            '\x08' => self.col = self.col.saturating_sub(1),
            '\t' => {
                let next = (self.col / 8 + 1) * 8;
                while self.col < next {
                    self.write(' ');
                }
            }
            c if c.is_control() => {}
            c => self.write(c),
        }
    }

    /// The line under the cursor, made if it is not there yet.
    fn line(&mut self) -> &mut Vec<char> {
        if self.lines.len() <= self.row {
            self.lines.resize_with(self.row + 1, Vec::new);
            if self.lines.len() > KEEP {
                let drop = self.lines.len() - KEEP;
                self.lines.drain(..drop);
                self.row -= drop;
            }
        }
        &mut self.lines[self.row]
    }

    fn write(&mut self, c: char) {
        let col = self.col;
        let line = self.line();
        if col < line.len() {
            line[col] = c;
        } else {
            line.resize(col, ' ');
            line.push(c);
        }
        self.col += 1;
    }

    fn down(&mut self, n: usize) {
        self.row += n;
        self.col = 0;
        self.line();
    }

    fn control(&mut self, last: char, params: &str) {
        // Private modes such as `?25l` (hide the cursor) change no text.
        if params.starts_with('?') {
            return;
        }
        let n: usize = params.split(';').next().and_then(|p| p.parse().ok()).unwrap_or(0);
        match last {
            'A' => self.row = self.row.saturating_sub(n.max(1)),
            'B' => {
                let col = self.col;
                self.down(n.max(1));
                self.col = col;
            }
            'E' => self.down(n.max(1)),
            'F' => {
                self.row = self.row.saturating_sub(n.max(1));
                self.col = 0;
            }
            'G' => self.col = n.saturating_sub(1),
            'K' => {
                let col = self.col;
                let line = self.line();
                match n {
                    0 => line.truncate(col),
                    1 => line.iter_mut().take(col + 1).for_each(|c| *c = ' '),
                    _ => line.clear(),
                }
            }
            // Clearing below the cursor; clearing the whole screen would
            // lose the log, so it is left alone.
            'J' if n == 0 => {
                let (row, col) = (self.row, self.col);
                self.line().truncate(col);
                self.lines.truncate(row + 1);
            }
            _ => {}
        }
    }

    /// Lines as shown, without trailing blanks or blank lines at the end.
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .lines
            .iter()
            .map(|l| l.iter().collect::<String>().trim_end().to_string())
            .collect();
        while out.last().is_some_and(|l| l.is_empty()) {
            out.pop();
        }
        out
    }

    pub fn output(&self) -> Output {
        let lines = self.lines();
        // A progress display redraws the lines from the cursor down; output
        // that only scrolls has the cursor on an empty line below the last.
        let live = &lines[self.row.min(lines.len())..];
        let amounts: Vec<Amount> = live.iter().filter_map(|l| amount(l)).collect();
        let step = live
            .iter()
            .find(|l| amount(l).is_some())
            .or_else(|| live.iter().find(|l| !l.trim().is_empty()))
            .or_else(|| lines.iter().rev().find(|l| !l.trim().is_empty()))
            .map(|l| step(l))
            .unwrap_or_default();
        Output {
            fraction: Amount::fraction(&amounts),
            step,
            needs: lines.iter().find_map(|l| needs(l)),
            lines,
        }
    }
}

/// How much of something is done, as one line says it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Amount {
    done: f64,
    total: f64,
    /// Sizes, which can be added up across lines; otherwise a count or a
    /// percentage.
    bytes: bool,
}

impl Amount {
    /// All lines together: the sizes added up when every line gives sizes.
    fn fraction(all: &[Amount]) -> Option<f32> {
        if all.is_empty() {
            return None;
        }
        let f = if all.iter().all(|a| a.bytes) {
            all.iter().map(|a| a.done).sum::<f64>() / all.iter().map(|a| a.total).sum::<f64>()
        } else {
            all.iter().map(|a| a.done / a.total).sum::<f64>() / all.len() as f64
        };
        Some(f.clamp(0.0, 1.0) as f32)
    }
}

/// How far along one line says something is: a percentage (`45%`, WinGet,
/// APT, pacman), a count (`3 of 7`), or `done/total` with or without sizes
/// (`39.1MB/356.4MB` from Homebrew, `[1/2/5 copied (3.4/10.2 MiB)]` from Nix,
/// where the middle of three is what is done).
pub fn fraction(line: &str) -> Option<f32> {
    amount(line).map(|a| (a.done / a.total).clamp(0.0, 1.0) as f32)
}

fn amount(line: &str) -> Option<Amount> {
    // Addresses and paths are full of slashes and numbers. A leading `(1/1)`
    // from WinGet and pacman counts packages, not progress.
    let line: String = line
        .split_whitespace()
        .enumerate()
        .filter(|(i, w)| !(*i == 0 && w.starts_with('(') && w.ends_with(')') && w.contains('/')))
        .map(|(_, w)| w)
        .filter(|w| !w.contains("://") && !w.starts_with("'/") && !(w.starts_with('/') && w.len() > 1))
        .collect::<Vec<_>>()
        .join(" ");
    percent(&line).or_else(|| count(&line)).or_else(|| ratio(&line))
}

/// `done/total` pairs on a line. Several counts, as Nix's `[1/0/4 built,
/// 1/56/58 copied (618.5/895.2 MiB)]`, add up; otherwise the first size.
fn ratio(s: &str) -> Option<Amount> {
    let all = ratios(s);
    let counts: Vec<&Amount> = all.iter().filter(|a| !a.bytes).collect();
    match counts.as_slice() {
        [] => all.first().copied(),
        [one] => Some(**one),
        many => Some(Amount {
            done: many.iter().map(|a| a.done).sum(),
            total: many.iter().map(|a| a.total).sum(),
            bytes: false,
        }),
    }
}

/// A number starting at byte `i` of `s`, and where it ends. Not part of a
/// word, a version or a path.
fn number_at(s: &str, i: usize) -> Option<(f64, usize)> {
    let before = s[..i].chars().next_back();
    if before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '/' | '_' | '-' | ':')) {
        return None;
    }
    let len = s[i..]
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len() - i);
    let digits = &s[i..i + len];
    if !digits.starts_with(|c: char| c.is_ascii_digit()) || digits.ends_with('.') || digits.matches('.').count() > 1 {
        return None;
    }
    Some((digits.parse().ok()?, i + len))
}

/// The numbers in `s`, with where each ends.
fn numbers(s: &str) -> impl Iterator<Item = (f64, usize)> + '_ {
    s.char_indices()
        .filter(|(_, c)| c.is_ascii_digit())
        .filter_map(move |(i, _)| number_at(s, i))
}

/// The last percentage on the line.
fn percent(s: &str) -> Option<Amount> {
    numbers(s)
        .filter(|&(n, end)| n <= 100.0 && s[end..].trim_start().starts_with('%'))
        .last()
        .map(|(n, _)| Amount {
            done: n,
            total: 100.0,
            bytes: false,
        })
}

/// `3 of 7`.
fn count(s: &str) -> Option<Amount> {
    numbers(s).find_map(|(done, end)| {
        let rest = s[end..].strip_prefix(" of ")?;
        let (total, _) = number_at(rest, 0)?;
        (total > 0.0 && done <= total && done.fract() == 0.0 && total.fract() == 0.0).then_some(Amount {
            done,
            total,
            bytes: false,
        })
    })
}

/// A size unit right after a number, or after one space, as its multiplier
/// and how much of `s` it takes.
fn unit(s: &str) -> Option<(f64, usize)> {
    let space = usize::from(s.starts_with(' '));
    let word: String = s[space..].chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    let k = match word.as_str() {
        "B" | "bytes" => 1.0,
        "kB" | "KB" | "K" | "k" => 1e3,
        "MB" | "M" => 1e6,
        "GB" | "G" => 1e9,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((k, space + word.len()))
}

/// Every `done/total` on the line, either side with a size unit, and
/// `running/done/total`.
fn ratios(s: &str) -> Vec<Amount> {
    numbers(s)
        .filter_map(|(first, end)| {
            let (first_unit, used) = unit(&s[end..]).map_or((None, 0), |(k, n)| (Some(k), n));
            let rest = s[end + used..].trim_start().strip_prefix('/')?;
            let skip = rest.len() - rest.trim_start().len();
            let (second, end2) = number_at(rest, skip)?;
            let (second_unit, used2) = unit(&rest[end2..]).map_or((None, 0), |(k, n)| (Some(k), n));
            let after = &rest[end2 + used2..];
            // Nix: running/done/expected.
            let third = after
                .strip_prefix('/')
                .and_then(|r| number_at(r, 0))
                .filter(|_| first_unit.is_none() && second_unit.is_none());
            let (done, total, bytes) = match third {
                Some((expected, _)) => (second, expected, false),
                None => {
                    // `3.4/10.2 MiB` names the unit once, for both.
                    let k2 = second_unit.unwrap_or(1.0);
                    let k1 = first_unit.unwrap_or(k2);
                    (first * k1, second * k2, second_unit.is_some())
                }
            };
            (total > 0.0 && done <= total * 1.0001).then_some(Amount { done, total, bytes })
        })
        .collect()
}

/// Spinner frames: Braille dots, as Homebrew and Nix draw them, and the
/// ASCII ones WinGet uses.
fn spinner(w: &str) -> bool {
    w.chars().all(|c| ('\u{2800}'..='\u{28ff}').contains(&c)) || matches!(w, "-" | "\\" | "|" | "/")
}

/// Bar glyphs: Homebrew's `#`, WinGet's blocks, `[====>  ]` and the like.
/// Not an arrow such as `->`.
fn bar(w: &str) -> bool {
    w.chars().all(|c| "#█▓▒░▏▎▍▌▋▊▉".contains(c))
        || (w.chars().count() >= 3 && w.chars().all(|c| "#=>-*[]|.".contains(c)))
}

/// A line as a step: no spinner, no bar, no runs of spaces, no `==>`.
fn step(line: &str) -> String {
    let words: Vec<&str> = line
        .split_whitespace()
        .skip_while(|w| spinner(w) || *w == "==>")
        .filter(|w| !bar(w))
        .collect();
    words.join(" ")
}

/// What `sudo` and system package managers say when they need root.
const ROOT: [&str; 6] = [
    "[sudo] passw",
    "no password was provided",
    "incorrect password attempt",
    "are you root",
    "unless you are root",
    "superuser privileges",
];
/// Questions that wait for an answer.
const QUESTION: [&str; 6] = [
    "[y/n]",
    "(y/n)",
    "[yes/no]",
    "[y] yes",
    "do you agree to",
    "press any key",
];

/// Whether a line waits for something only a person can give.
pub fn needs(line: &str) -> Option<Need> {
    let l = line.trim().to_lowercase();
    let sudo = l.starts_with("sudo:") && (l.contains("passw") || l.contains("terminal"));
    if sudo || l.ends_with("password:") || ROOT.iter().any(|p| l.contains(p)) {
        Some(Need::Admin)
    } else if QUESTION.iter().any(|p| l.contains(p)) {
        Some(Need::Answer)
    } else {
        None
    }
}

impl CommandLine {
    /// Whether the system asks for permission in a window of its own first.
    pub fn asks_in_dialog(&self) -> bool {
        self.program.file_stem().is_some_and(|p| p == "pkexec")
    }

    /// Run to completion for the window, telling `report` what it prints as
    /// it goes, a few times a second at most and once more at the end.
    /// `askpass`: a program that asks for the administrator password in a
    /// dialog, for `sudo -A` (Homebrew passes `-A` when it is set).
    pub fn run_watched(&self, askpass: Option<&Path>, report: &mut dyn FnMut(Output)) -> Result<()> {
        report(Output::starting(self));
        let (mut child, readers) = spawn(self, askpass)?;
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        for mut reader in readers {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                // A terminal whose program has ended reads as an error on Linux.
                while let Ok(n @ 1..) = reader.read(&mut buf) {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        let mut screen = Screen::default();
        let mut told = Instant::now();
        let mut fresh = false;
        let mut ended: Option<Instant> = None;
        loop {
            match rx.recv_timeout(THROTTLE) {
                Ok(bytes) => {
                    screen.feed(&bytes);
                    fresh = true;
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if fresh && told.elapsed() >= THROTTLE {
                report(screen.output());
                told = Instant::now();
                fresh = false;
            }
            if ended.is_none() && child.try_wait()?.is_some() {
                ended = Some(Instant::now());
            }
            if ended.is_some_and(|t| t.elapsed() > GRACE) {
                break;
            }
        }
        rx.try_iter().for_each(|bytes| screen.feed(&bytes));
        let status = child.wait()?;
        let out = screen.output();
        let needs = out.needs;
        report(out);
        if !status.success() && !nothing_newer(&self.args, status.code()) {
            let how = match status.code() {
                Some(code) => format!("exit code {code}"),
                None => status.to_string(),
            };
            let advice = needs
                .map(|n| format!(" {}", n.sentence(askpass.is_some())))
                .unwrap_or_default();
            bail!("`{}` failed with {how}.{advice}", self.display());
        }
        Ok(())
    }
}

type Readers = Vec<Box<dyn Read + Send>>;

/// The program `sudo -A` runs for the password: the standard macOS dialog.
/// What the user types goes from the dialog to `sudo`, never to Rustyard.
#[cfg(target_os = "macos")]
const ASKPASS: &str = r#"#!/bin/sh
# Written by Rustyard: asks for the administrator password for sudo -A.
exec /usr/bin/osascript \
  -e 'display dialog "Homebrew needs your administrator password to update Rustyard." default answer "" with hidden answer with title "Rustyard" with icon caution buttons {"Cancel", "OK"} default button "OK"' \
  -e 'text returned of result'
"#;

/// Put the password dialog program in `dir`, readable and runnable only by
/// this user.
#[cfg(target_os = "macos")]
pub fn askpass(dir: &Path) -> Result<Option<PathBuf>> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::create_dir_all(dir)?;
    let path = dir.join("askpass");
    let next = dir.join(format!(".askpass-{}", std::process::id()));
    let _ = std::fs::remove_file(&next);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&next)?;
    std::io::Write::write_all(&mut file, ASKPASS.as_bytes())?;
    drop(file);
    std::fs::rename(&next, &path)?;
    Ok(Some(path))
}

/// Elsewhere there is no dialog to show: system package managers ask
/// through polkit's own.
#[cfg(not(target_os = "macos"))]
pub fn askpass(_dir: &Path) -> Result<Option<PathBuf>> {
    Ok(None)
}

/// Start the command on a pseudo-terminal of its own.
#[cfg(unix)]
fn spawn(cmd: &CommandLine, askpass: Option<&Path>) -> Result<(std::process::Child, Readers)> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::process::CommandExt;
    let (mut master, mut slave) = (-1, -1);
    let mut size = libc::winsize {
        ws_row: ROWS,
        ws_col: COLUMNS,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: openpty only writes the two descriptors, which are owned right
    // after; the name and terminal settings are optional.
    let opened = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut size,
        )
    };
    if opened != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: both are open and nothing else owns them.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    for fd in [&master, &slave] {
        // SAFETY: a valid descriptor. The command gets the terminal as its
        // output only, not these.
        unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    let mut command = std::process::Command::new(&cmd.program);
    command
        .args(&cmd.args)
        .stdin(std::process::Stdio::null())
        .stdout(slave.try_clone()?)
        .stderr(slave)
        .env("TERM", "xterm-256color")
        .env("COLUMNS", COLUMNS.to_string())
        .env("LINES", ROWS.to_string());
    if let Some(askpass) = askpass {
        command.env("SUDO_ASKPASS", askpass);
    }
    // SAFETY: setsid is async-signal-safe. A new session has no controlling
    // terminal, so nothing can open /dev/tty and wait there for a password.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    // Our copies of the terminal's other end go with `command`, so reading
    // ends once the command and what it started have closed theirs.
    drop(command);
    Ok((child, vec![Box::new(std::fs::File::from(master))]))
}

/// Windows has no terminal to lend: the output comes through pipes, and the
/// command opens no window.
#[cfg(windows)]
fn spawn(cmd: &CommandLine, _askpass: Option<&Path>) -> Result<(std::process::Child, Readers)> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = std::process::Command::new(&cmd.program)
        .args(&cmd.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let mut readers: Readers = Vec::new();
    if let Some(out) = child.stdout.take() {
        readers.push(Box::new(out));
    }
    if let Some(err) = child.stderr.take() {
        readers.push(Box::new(err));
    }
    Ok((child, readers))
}

/// No processes to run, as in the Cloudflare Worker (WebAssembly).
#[cfg(not(any(unix, windows)))]
fn spawn(cmd: &CommandLine, _askpass: Option<&Path>) -> Result<(std::process::Child, Readers)> {
    crate::bail!("{}: this build of Rustyard cannot run programs", cmd.program.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(bytes: &[u8]) -> Screen {
        let mut s = Screen::default();
        s.feed(bytes);
        s
    }

    fn at(haystack: &[u8], needle: &str) -> usize {
        haystack
            .windows(needle.len())
            .position(|w| w == needle.as_bytes())
            .unwrap_or_else(|| panic!("no {needle:?}"))
    }

    /// `brew fetch --cask visual-studio-code` on a terminal, a few of its
    /// frames: a spinner, then a bar with sizes redrawn on one line.
    const BREW: &[u8] = include_bytes!("../testdata/console/brew-fetch-cask.raw");
    /// Two downloads at once: Homebrew redraws both lines, moving the cursor
    /// back up, and prints finished ones above the rest.
    const BREW_TWO: &[u8] = include_bytes!("../testdata/console/brew-fetch-two-casks.raw");

    #[test]
    fn brew_progress_is_one_line_that_fills() {
        // Before the first frame with sizes, there is nothing to measure.
        let start = screen(&BREW[..at(BREW, "##   ")]).output();
        assert_eq!(start.fraction, None);
        assert_eq!(start.step, "Cask visual-studio-code (1.151.0)");

        let mut s = Screen::default();
        let frame = at(BREW, "181.9MB/356.4MB") + 40;
        s.feed(&BREW[..frame]);
        let mid = s.output();
        let f = mid.fraction.expect("a fraction");
        assert!((f - 181.9 / 356.4).abs() < 0.001, "{f}");
        assert_eq!(
            mid.step,
            "Cask visual-studio-code (1.151.0) Downloading 181.9MB/356.4MB"
        );
        assert_eq!(mid.lines.len(), 2, "{:?}", mid.lines);

        s.feed(&BREW[frame..]);
        let end = s.output();
        assert_eq!(
            end.lines,
            [
                "==> Fetching visual-studio-code from homebrew/cask",
                "✔\u{fe0e} Cask visual-studio-code (1.151.0)                 Verified    356.4MB/356.4MB",
            ]
        );
        assert_eq!(end.needs, None);
    }

    #[test]
    fn brew_downloads_side_by_side_add_up() {
        let mid = screen(&BREW_TWO[..at(BREW_TWO, "110.1MB/168.8MB") + 40]).output();
        assert_eq!(mid.lines.len(), 5, "{:#?}", mid.lines);
        let f = mid.fraction.expect("a fraction");
        let want = ((100.2 + 110.1) / (356.4 + 168.8)) as f32;
        assert!((f - want).abs() < 0.001, "{f} != {want}");
        assert_eq!(
            mid.step,
            "Cask visual-studio-code (1.151.0) Downloading 100.2MB/356.4MB"
        );

        let end = screen(BREW_TWO).output();
        assert_eq!(
            end.lines.iter().map(|l| step(l)).collect::<Vec<_>>(),
            [
                "Fetching: visual-studio-code, firefox",
                "Fetching visual-studio-code from homebrew/cask",
                "Fetching firefox from homebrew/cask",
                "✔\u{fe0e} Cask firefox (162.0.1) Verified 168.8MB/168.8MB",
                "✔\u{fe0e} Cask visual-studio-code (1.151.0) Verified 356.4MB/356.4MB",
            ]
        );
    }

    #[test]
    fn plain_output_scrolls() {
        let out = screen(b"==> Upgrading 1 outdated package:\nrustyardorg/tap/rustyard 0.6.1 -> 0.8.1\n").output();
        assert_eq!(out.lines.len(), 2);
        assert_eq!(out.step, "rustyardorg/tap/rustyard 0.6.1 -> 0.8.1");
        assert_eq!(out.fraction, None, "versions are not progress");
    }

    #[test]
    fn characters_cut_between_reads_survive() {
        let text = "✔︎ done\n".as_bytes();
        let mut s = Screen::default();
        s.feed(&text[..1]);
        s.feed(&text[1..]);
        assert_eq!(s.lines(), ["✔︎ done"]);
    }

    #[test]
    fn keeps_the_newest_lines() {
        let mut s = Screen::default();
        for i in 0..KEEP + 10 {
            s.feed(format!("line {i}\n").as_bytes());
        }
        let lines = s.lines();
        assert_eq!(lines.len(), KEEP - 1);
        assert_eq!(lines.last().unwrap(), &format!("line {}", KEEP + 9));
    }

    #[test]
    fn reads_percentages_counts_and_sizes() {
        let f = |l: &str| fraction(l).map(|f| (f * 1000.0).round() / 1000.0);
        // APT and pacman.
        assert_eq!(f("Progress: [ 45%] [#########.................]"), Some(0.45));
        assert_eq!(
            f("(1/1) upgrading helix          [######################] 100%"),
            Some(1.0)
        );
        assert_eq!(f("Unpacking foo (2 of 4)"), Some(0.5));
        // Cargo.
        assert_eq!(f("    Building [=======>    ] 45/120: serde"), Some(0.375));
        assert_eq!(f("Downloading  512.0KB/356.4MB"), Some(0.001));
        assert_eq!(f("rustyardorg/tap/rustyard 0.6.1 -> 0.8.1"), None);
        assert_eq!(
            f("==> Downloading https://github.com/rustyardorg/rustyard/releases/download/v0.8.1/x.zip"),
            None
        );
        assert_eq!(f("Downloading 12.3KB/-------"), None, "no total yet");
        assert_eq!(f("2026-12-18 12:30:01"), None);
    }

    /// Lines from `winget install` and `winget upgrade`, as pasted in
    /// microsoft/winget-cli issues 6455, 4679, 5641 and 6101.
    #[test]
    fn reads_winget() {
        let f = |l: &str| fraction(l).map(|f| (f * 100.0).round() / 100.0);
        assert_eq!(f("  ██████████████████████████████  1.90 MB / 1.90 MB"), Some(1.0));
        assert_eq!(f("  ██████████████████████████████   162 MB /  162 MB"), Some(1.0));
        assert_eq!(f("  ████████████████████████████▌   95%"), Some(0.95));
        assert_eq!(f(" ████████████████████████████▒▒  95%"), Some(0.95));
        assert_eq!(f("  ████████████████████████████▌    95%"), Some(0.95));
        assert_eq!(f("(1/1) Found FFmpeg [Gyan.FFmpeg] Version 7.0.1"), None);
        assert_eq!(
            f("Downloading https://github.com/GyanD/codexffmpeg/releases/download/7.0.1/ffmpeg-7.0.1-full_build.zip"),
            None
        );
        assert_eq!(step("  ████████████████████████████▌   95%"), "95%");
        assert_eq!(
            step("  ██████████████████████████████  66.4 MB / 66.4 MB"),
            "66.4 MB / 66.4 MB"
        );
        assert_eq!(
            needs("Do you agree to all the source agreements terms?"),
            Some(Need::Answer)
        );
        assert_eq!(needs("[Y] Yes  [N] No:"), Some(Need::Answer));
        assert_eq!(needs("Successfully verified installer hash"), None);
    }

    /// Nix's status line, as pasted in NixOS/nix issues 3352, 15668, 6788
    /// and 10683, and its plain log lines (11137, 10451).
    #[test]
    fn reads_nix() {
        let f = |l: &str| fraction(l).map(|f| (f * 1000.0).round() / 1000.0);
        // Builds and copies together: (0 + 56) / (4 + 58).
        assert_eq!(
            f(
                "[1/0/4 built, 1/56/58 copied (618.5/895.2 MiB), 133.3/244.4 MiB DL] fetching rustc-1.40.0 from https://cache.nixos.org"
            ),
            Some(0.903)
        );
        assert_eq!(
            f(
                "[2/49/1428 built, 1/57/58 copied (762.2/912.6 MiB), 370.8/479.5 MiB DL] building gnum4-1.4.20 (configurePhase): checking for"
            ),
            Some(0.071)
        );
        assert_eq!(
            f("[1/0/4 built, 133.3/244.4 MiB DL] fetching rustc-1.40.0 from https://cache.nixos.org"),
            Some(0.0)
        );
        assert_eq!(
            f(
                "[9.7/47.6 MiB DL] downloading 'https://github.com/NixOS/nixpkgs/archive/d233902339c02a9c334e7e593de68855ad26c4cb.tar.gz'"
            ),
            Some(0.204)
        );
        // Nix sometimes downloads more than it expected, or prints no total.
        assert_eq!(
            f(
                "[51.3/48.4 MiB DL] downloading 'https://api.github.com/repos/nixos/nixpkgs/tarball/19881b5710ada6c19a33f3e43d0c83e08f70509d'"
            ),
            None
        );
        assert_eq!(
            f(
                "[21.0//0.0 MiB DL] downloading 'https://api.github.com/repos/nixos/nixpkgs/tarball/6c32cca15538df73697871e98e75867447b86cb8'"
            ),
            None
        );
        assert_eq!(f("[6 built, 246 copied (1010.4 MiB), 265.2 MiB DL]"), None);
        assert_eq!(
            f(
                "copying path '/nix/store/bihw7p4zdqwyxmnc8h67c06lnjkvdan8-xgcc-13.3.0-libgcc' from 'https://cache.nixos.org'..."
            ),
            None
        );
        assert_eq!(
            f("building '/nix/store/vvr8mvb7wfffqinzfxymhsgp9bfw1vxy-nixos-version.drv'..."),
            None
        );
        // The status line is redrawn in place under the log.
        let mut s = Screen::default();
        s.feed(b"\r\x1b[K[0/1/2 built] building hello\x1b[K");
        s.feed(b"\r\x1b[Kbuilding '/nix/store/abc-hello.drv'...\n\r[1/1/2 built] building world\x1b[K");
        let out = s.output();
        assert_eq!(
            out.lines,
            ["building '/nix/store/abc-hello.drv'...", "[1/1/2 built] building world"]
        );
        assert_eq!(out.fraction, Some(0.5));
        assert_eq!(out.step, "[1/1/2 built] building world");
    }

    #[test]
    fn steps_drop_spinners_and_bars() {
        assert_eq!(
            step("⠓ Cask visual-studio-code (1.151.0) ########        Downloading 181.9MB/356.4MB"),
            "Cask visual-studio-code (1.151.0) Downloading 181.9MB/356.4MB"
        );
        assert_eq!(step("==> Upgrading rustyard"), "Upgrading rustyard");
    }

    #[test]
    fn knows_what_it_cannot_answer() {
        use Need::*;
        assert_eq!(
            needs(
                "sudo: a terminal is required to read the password; either use the -S option to read from standard input or configure an askpass helper"
            ),
            Some(Admin)
        );
        assert_eq!(needs("Password:"), Some(Admin));
        assert_eq!(
            needs("E: Unable to acquire the dpkg frontend lock (/var/lib/dpkg/lock-frontend), are you root?"),
            Some(Admin)
        );
        assert_eq!(
            needs("error: you cannot perform this operation unless you are root."),
            Some(Admin)
        );
        // Cancelled in the password dialog.
        assert_eq!(needs("sudo: no password was provided"), Some(Admin));
        assert_eq!(needs(":: Proceed with installation? [Y/n]"), Some(Answer));
        assert_eq!(needs("==> Upgrading rustyard"), None);
    }

    #[cfg(unix)]
    #[test]
    fn runs_on_a_terminal_of_its_own() {
        let sh = |script: &str| CommandLine {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
        };
        // A terminal for its output, of a size, and none to ask a password on.
        let probe = sh(
            "test -t 1 && echo tty; printf '%s\\n' \"$COLUMNS\"; printf '50%%\\r'; sleep 0.3; \
             printf '100%%\\n'; (: > /dev/tty) 2>/dev/null || echo no-tty",
        );
        let mut seen = Vec::new();
        probe.run_watched(None, &mut |o| seen.push(o)).unwrap();
        assert!(seen[0].step.starts_with("Starting sh -c"), "{:?}", seen[0]);
        assert!(seen.iter().any(|o| o.fraction == Some(0.5)), "{seen:#?}");
        let last = seen.last().unwrap();
        assert_eq!(last.lines, ["tty", "100", "100%", "no-tty"]);

        let err = sh("echo 'sudo: a password is required'; exit 3")
            .run_watched(None, &mut |_| {})
            .unwrap_err();
        assert!(err.0.contains("exit code 3"), "{err}");
        assert!(err.0.contains("administrator password"), "{err}");
    }
}
