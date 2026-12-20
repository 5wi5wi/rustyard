use clap::{Parser, Subcommand};
use rustyard_core::config::Config;
use rustyard_core::install::{self, Host, Installed, Progress};
use rustyard_core::manifest::Relation;
use rustyard_core::paths::Paths;
use rustyard_core::pkgmgr::{Manager, Task};
use rustyard_core::platform::Os;
use rustyard_core::receipts::{self, Method};
use rustyard_core::registry::{self, Index};
use rustyard_core::{Result, api, bail, oxidize, pathenv, replace, search, self_install, self_update, version};
use std::io::{IsTerminal, Write};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "https://github.com/rustyardorg/rustyard";
const EDITION: self_update::Edition = if cfg!(feature = "gui") {
    self_update::Edition::App
} else {
    self_update::Edition::Cli
};

#[derive(Parser)]
#[command(name = "rustyard", version, about = "There's a Rust alternative for that.")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Search applications, or what they replace ("vscode", "grep").
    Search {
        query: Vec<String>,
        /// Print the results as JSON, for scripts and AI agents.
        #[arg(long)]
        json: bool,
    },
    /// Show details about an application.
    Info {
        app: String,
        /// Print the details as JSON, for scripts and AI agents.
        #[arg(long)]
        json: bool,
    },
    /// Install an application next to what you already have.
    Install {
        app: String,
        /// Do not ask for confirmation.
        #[arg(short, long)]
        yes: bool,
    },
    /// Install an application and let it take over the old program's name in
    /// your terminals ("rustyard replace eza" makes `ls` open eza).
    Replace {
        app: String,
        /// Make the old name stop working instead of opening the new app.
        #[arg(long)]
        retire: bool,
        /// Do not ask for confirmation.
        #[arg(short, long)]
        yes: bool,
    },
    /// Undo `replace`: the old name opens the original program again.
    Restore { app: String },
    /// Update installed applications, or Rustyard itself ("rustyard update
    /// rustyard").
    Update {
        app: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(short, long)]
        yes: bool,
        /// Only apps with auto-update on, and only updates that can run
        /// unattended (verified, portable, no admin rights). For schedulers.
        #[arg(long)]
        auto: bool,
    },
    /// Turn automatic updates on or off for an application, or list them.
    AutoUpdate {
        app: Option<String>,
        /// Turn it off instead.
        #[arg(long)]
        off: bool,
    },
    /// Choose how applications are installed: `direct`, or a package manager
    /// on this computer such as `winget`. Without a choice, show it.
    InstallWith { choice: Option<String> },
    /// Remove an application Rustyard installed.
    Uninstall {
        app: String,
        #[arg(short, long)]
        yes: bool,
    },
    /// List installed applications.
    List {
        /// Print the list as JSON, for scripts and AI agents.
        #[arg(long)]
        json: bool,
    },
    /// Find software on this computer that has a Rust alternative.
    Oxidize,
    /// Download the latest registry.
    Sync,
    /// Show where programs are installed and whether that is on PATH.
    Path {
        /// Add the directory to your PATH.
        #[arg(long)]
        add: bool,
    },
    /// Serve the Model Context Protocol on stdin and stdout, so AI agents
    /// (Claude Code, Codex, Cursor) can search and install through Rustyard.
    Mcp,
    /// Install or remove Rustyard itself.
    #[command(name = "self", subcommand)]
    SelfCmd(SelfCommand),
    /// Open the graphical interface (the default with no command).
    Gui,
}

#[derive(Subcommand)]
pub enum SelfCommand {
    /// Install this copy of Rustyard for your user on Windows: a fixed folder,
    /// the Start menu, Installed apps and PATH.
    Install,
    /// Remove Rustyard installed with `self install`. The apps it installed
    /// stay unless you pass --apps.
    Uninstall {
        /// Also uninstall the apps Rustyard installed, except those that came
        /// with an installer of their own: remove these under Installed apps.
        #[arg(long)]
        apps: bool,
    },
}

/// `rustyard self install`, also run by the setup program: what was done.
pub(crate) fn install_self(paths: &Paths) -> Result<self_install::Installed> {
    let Some(exe) = self_update::this_program() else {
        bail!("cannot find where Rustyard is installed");
    };
    self_install::install(paths, VERSION, &exe)
}

/// Needs neither the registry nor the network.
fn run_self(cmd: SelfCommand) -> Result<()> {
    let paths = Paths::detect()?;
    match cmd {
        SelfCommand::Install => {
            let done = install_self(&paths)?;
            for s in done.steps {
                println!("{s}");
            }
            println!("Open Rustyard from the Start menu, or run `rustyard` in a new terminal.");
        }
        SelfCommand::Uninstall { apps } => {
            // `println!` ends Rustyard when the output is closed, which must not
            // be before everything is gone.
            let say = |line: String| drop(writeln!(std::io::stdout(), "{line}"));
            let mut failed = 0;
            let mut names_left = false;
            if apps {
                let (mut notes, mut again, mut first) = (Vec::new(), Vec::new(), Vec::new());
                for r in receipts::load_all(&paths) {
                    match install::remove(&r, &paths, true) {
                        Ok(out) => {
                            let had_names = replace::has_names(&paths, &r);
                            if let (_, Some(note)) = install::give_back_names(&r, &paths, false) {
                                again.push((r.clone(), had_names));
                                first.push(note);
                            }
                            say(format!("{} uninstalled ({} items removed).", r.name, out.removed.len()));
                            for k in out.kept {
                                let k = k.display();
                                say(format!("  left in place, because it is not Rustyard's: {k}"));
                            }
                            if let Some(m) = out.message {
                                say(format!("  {m}"));
                            }
                        }
                        Err(e) => {
                            failed += 1;
                            let _ = writeln!(std::io::stderr(), "{}: {e}", r.name);
                        }
                    }
                }
                // Once more, as no later start of Rustyard repairs what is left,
                // and a later app may have made the first note untrue.
                let mut told = false;
                for (r, had_names) in again {
                    let (left, note) = install::give_back_names(&r, &paths, false);
                    names_left |= left;
                    let given_back = replace::uninstall_note(&paths, &r.name);
                    // With no name left, what still fails is the same for every
                    // app by now.
                    if !left && note.is_some() && note != given_back && std::mem::replace(&mut told, true) {
                        continue;
                    }
                    // The first try may have taken out all it could.
                    notes.extend(note.or(given_back.filter(|_| had_names)));
                }
                notes.extend(replace::clear_lines(&paths, &first, &notes));
                for (i, note) in notes.iter().enumerate() {
                    if !notes[..i].contains(note) {
                        say(note.clone());
                    }
                }
            }
            for s in self_install::uninstall(&paths)? {
                say(s);
            }
            let apps = (failed > 0).then(|| format!("{failed} app(s) could not be uninstalled"));
            let names = names_left.then(|| "some old names may be left".to_string());
            if let Some(why) = [apps, names]
                .into_iter()
                .flatten()
                .reduce(|a, b| format!("{a}, and {b}"))
            {
                bail!("{why}; see above.");
            }
        }
    }
    Ok(())
}

pub(crate) struct Ctx {
    pub(crate) paths: Paths,
    pub(crate) config: Config,
    pub(crate) host: Host,
    pub(crate) index: Index,
    /// What to tell the user once: the settings could not be read.
    pub(crate) notice: Option<String>,
}

impl Ctx {
    fn new() -> Result<Ctx> {
        Ctx::with_paths(Paths::detect()?)
    }

    pub(crate) fn with_paths(paths: Paths) -> Result<Ctx> {
        let (config, notice) = Config::load_noting(&paths);
        let host = Host::detect().ok_or_else(|| rustyard_core::Error::new("unsupported operating system"))?;
        let index = registry::load(&paths);
        Ok(Ctx {
            paths,
            config,
            host,
            index,
            notice,
        })
    }

    /// Refresh the registry before operations that install software.
    /// Offline is fine: the cached registry is used.
    pub(crate) fn sync(&mut self, quiet: bool) {
        match registry::sync(&self.paths, &self.config.registry_url, &self.index) {
            Ok(registry::SyncOutcome::Updated(i)) => {
                if !quiet {
                    println!("Registry updated ({} applications).", i.apps.len());
                }
                self.index = i;
            }
            Ok(registry::SyncOutcome::Unchanged) => {
                if !quiet {
                    println!("Registry is up to date.");
                }
            }
            Err(e) => eprintln!("note: using the cached registry ({e})"),
        }
        self.warn_pulled();
    }

    fn warn_pulled(&self) {
        let installed = receipts::load_all(&self.paths);
        for (r, b) in self.index.blocked_installs(&installed) {
            eprintln!(
                "warning: {} {} was pulled from Rustyard on {}: {} Remove it with `rustyard uninstall {}`.",
                r.name,
                version::display(&r.version),
                b.date,
                b.reason,
                r.id
            );
        }
    }

    pub(crate) fn app(&self, name: &str) -> Result<&registry::App> {
        resolve(&self.index, name, self.host.platform.os)
    }

    /// The id an installed app's receipt is stored under. Accepts the same
    /// names as `install` (display name, binary).
    pub(crate) fn installed_id(&self, name: &str) -> String {
        installed_id(&self.paths, &self.index, name, self.host.platform.os)
    }
}

fn resolve<'a>(index: &'a Index, name: &str, os: Os) -> Result<&'a registry::App> {
    if let Some(a) = index.app(name) {
        return Ok(a);
    }
    let norm = registry::normalize(name);
    if let Some(a) = index
        .apps
        .iter()
        .find(|a| registry::normalize(&a.manifest.name) == norm || a.manifest.binaries.iter().any(|b| b == name))
    {
        return Ok(a);
    }
    match search::search(index, name, Some(os)).first() {
        Some(h) => bail!("no application called `{name}`. Did you mean `{}`?", h.app.id()),
        None => bail!("no application called `{name}`"),
    }
}

fn installed_id(paths: &Paths, index: &Index, name: &str, os: Os) -> String {
    // An installed app's own id comes first: it may have left the registry,
    // and its id may be the name of another app's program.
    if receipts::load(paths, name).is_some() {
        return name.to_string();
    }
    resolve(index, name, os).map_or_else(|_| name.to_string(), |a| a.id().to_string())
}

/// The user's answer. Fails when nobody can give one, as a script would take
/// "no" for done.
fn confirm(question: &str, yes: bool) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        bail!("{question} Refusing without confirmation; pass --yes.");
    }
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut s = String::new();
    Ok(std::io::stdin().read_line(&mut s).is_ok() && matches!(s.trim().to_lowercase().as_str(), "y" | "yes"))
}

/// Counts the updates that failed, after saying why, so that the rest still run.
#[derive(Default)]
struct Failed(usize);

impl Failed {
    fn add(&mut self, name: &str, why: &rustyard_core::Error) {
        self.0 += 1;
        // `eprintln!` would end Rustyard when nobody reads its errors.
        let _ = writeln!(std::io::stderr(), "{name}: {why}");
    }

    fn check(self) -> Result<()> {
        if self.0 > 0 {
            bail!("{} app(s) could not be updated; see above.", self.0);
        }
        Ok(())
    }
}

fn progress(p: Progress) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    match p {
        Progress::Download { done, total } => {
            let last = LAST.load(Ordering::Relaxed);
            if done < last {
                LAST.store(0, Ordering::Relaxed);
            } else if done - last < 512 * 1024 && done != total {
                return;
            }
            LAST.store(done, Ordering::Relaxed);
            if total > 0 {
                eprint!(
                    "\r  downloading {:>5.1} / {:.1} MB",
                    done as f64 / 1e6,
                    total as f64 / 1e6
                );
            } else {
                eprint!("\r  downloading {:>5.1} MB", done as f64 / 1e6);
            }
        }
        Progress::Verify => eprintln!("\n  verifying checksum"),
        Progress::Extract => eprintln!("  extracting"),
        Progress::Install => eprintln!("  installing"),
        Progress::Run(cmd) => eprintln!("  running: {cmd}"),
        // The command shares the terminal and prints there itself.
        Progress::Output(_) => {}
    }
}

fn update_self(ctx: &Ctx, yes: bool, auto: bool) -> Result<()> {
    let Some(release) = self_update::available(&ctx.index, VERSION) else {
        println!("Rustyard {VERSION} is the newest version.");
        return Ok(());
    };
    let new = version::display(&release.version);
    let exe = self_update::this_program();
    if let Some(m) = exe
        .as_deref()
        .and_then(self_update::managed_elsewhere)
        .filter(|m| m.package.is_none())
    {
        if auto {
            println!("Rustyard {VERSION} → {new}. {}", m.sentence());
            return Ok(());
        }
        bail!("Rustyard {VERSION} → {new}. {}", m.sentence());
    }
    println!("Rustyard {VERSION} → {new}");
    if !confirm("Update Rustyard?", yes)? {
        return Ok(());
    }
    let Some(exe) = exe else {
        bail!("cannot find where Rustyard is installed");
    };
    self_update::update(
        release,
        EDITION,
        ctx.host.platform,
        &exe,
        &ctx.paths,
        true,
        &mut progress,
    )?;
    println!("Rustyard updated to {new}.");
    Ok(())
}

fn install_one(ctx: &Ctx, id: &str, yes: bool, verb: &str) -> Result<bool> {
    let app = ctx.app(id)?;
    let installed = receipts::load(&ctx.paths, app.id());
    let plan = install::plan_for(app, &ctx.host, &ctx.config, installed.as_ref(), &ctx.index.blocked)?;
    println!("{}", version::titled(&app.manifest.name, &plan.version));
    println!("  {}", plan.summary());
    if let Some(cmd) = plan.command() {
        println!("  Command: {cmd}");
        println!("  {}", plan.verification.explain());
    } else {
        println!("  {}", plan.verification.label());
    }
    if let Some(n) = app.unofficial_note() {
        println!("  {n}");
    }
    if let Some(n) = app.partial_rust_note() {
        println!("  {n}");
    }
    for n in plan.new_project_warning(app) {
        println!("  {n}");
    }
    for n in &plan.notes {
        println!("  note: {n}");
    }
    if plan.elevated {
        println!("  The system will ask for an administrator password.");
    }
    if !confirm(&format!("{verb} {}?", app.manifest.name), yes)? {
        return Ok(false);
    }
    let Installed { receipt: r, note } = install::execute(&plan, app, &ctx.host, &ctx.paths, true, &mut progress)?;
    warn_of(note);
    let first = installed.is_none() && !matches!(r.method, Method::Assisted { .. });
    if let Method::Package { manager, .. } = &r.method {
        println!("{} is installed and up to date in {}.", r.name, manager.label());
        if first {
            ask_for_a_star(ctx);
        }
        return Ok(true);
    }
    println!(
        "{} {} {}.",
        r.name,
        version::display(&r.version),
        if verb == "Update" { "updated" } else { "installed" }
    );
    if let Some(behind) = install::behind(&r, &plan.version) {
        println!("  {behind}");
    }
    println!("  {}", r.verification.label());
    if !r.verification.is_verified() {
        println!("  {}", r.verification.explain());
    }
    if !r.executables.is_empty() {
        let names: Vec<String> = r
            .executables
            .iter()
            .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .collect();
        println!("  Run it with: {}", names.join(", "));
        if !pathenv::bin_on_path(&ctx.paths) {
            println!(
                "  {} is not on your PATH yet; run `rustyard path --add`.",
                ctx.paths.bin.display()
            );
        }
    }
    if let Method::Assisted { .. } = r.method {
        println!("  Finish the installation in the installer window that opened.");
    }
    if first {
        ask_for_a_star(ctx);
    }
    Ok(true)
}

/// Prints an install's note. The install worked; only the old names are behind.
fn warn_of(note: Option<String>) {
    if let Some(n) = note {
        eprintln!("warning: {n}");
    }
}

fn ask_for_a_star(ctx: &Ctx) {
    if !std::io::stdout().is_terminal() {
        return;
    }
    let mut config = Config::load(&ctx.paths);
    if config.star_asked {
        return;
    }
    config.star_asked = true;
    if config.save(&ctx.paths).is_ok() {
        println!("\nIf Rustyard saved you time, a star on GitHub helps more people find it: {REPO}");
    }
}

pub fn run(cmd: Command) -> Result<()> {
    let cmd = match cmd {
        Command::SelfCmd(s) => return run_self(s),
        cmd => cmd,
    };
    let mut ctx = Ctx::new()?;
    // The MCP server tells the agent in its first answer instead.
    if let Some(notice) = ctx.notice.as_ref().filter(|_| !matches!(cmd, Command::Mcp)) {
        eprintln!("warning: {notice}");
    }
    // Best effort and silent: it is not what the user asked for, and stdout
    // carries the protocol for `mcp`.
    if replace::behind(&ctx.paths) {
        let _ = replace::sync(&ctx.paths);
    }
    match cmd {
        Command::Gui | Command::SelfCmd(_) => unreachable!(),
        Command::Mcp => return crate::mcp::serve(ctx),
        Command::Search { query, json } => {
            let q = query.join(" ");
            let installed = receipts::load_all(&ctx.paths);
            let hits = search::search(&ctx.index, &q, Some(ctx.host.platform.os));
            if json {
                let items = hits.iter().map(|h| api::search_result(&ctx.index, h)).collect();
                return print_json(&api::List::new(&ctx.index, items));
            }
            if hits.is_empty() {
                println!("Nothing found for \"{q}\".");
            }
            for h in hits.iter().take(20) {
                let a = h.app;
                let mut tags = Vec::new();
                if let Some((name, rel)) = &h.replaces {
                    tags.push(format!("{} for {name}", rel.label().to_lowercase()));
                }
                if !a.supports(ctx.host.platform.os) && a.manifest.kind == rustyard_core::manifest::Kind::Application {
                    tags.push(format!("not available for {}", ctx.host.platform.os.label()));
                }
                if a.manifest.kind != rustyard_core::manifest::Kind::Application {
                    tags.push(a.manifest.kind.label().to_lowercase());
                }
                if a.unofficial().is_some() {
                    tags.push("unofficial".into());
                }
                if a.partial_rust() {
                    tags.push("partly Rust".into());
                }
                if installed.iter().any(|r| r.id == a.id()) {
                    tags.push("installed".into());
                }
                println!(
                    "{:<14} {:<55} {:>7}★  {}",
                    a.id(),
                    truncate(a.description(), 55),
                    a.meta.stars,
                    tags.join(", ")
                );
            }
        }
        Command::Info { app, json } => {
            let a = ctx.app(&app)?;
            if json {
                return print_json(&local_detail(&ctx, a));
            }
            println!("{} ({})", a.manifest.name, a.manifest.kind.label());
            println!("  {}", a.description());
            if let Some(n) = a.unofficial_note() {
                println!("  {n}");
            }
            if let Some(n) = a.partial_rust_note() {
                println!("  {n}");
            }
            println!("  Repository: {}", a.manifest.repository);
            if let Some(v) = &a.meta.latest_version {
                println!("  Latest:     {}", version::display(v));
            }
            if let Some(l) = &a.meta.license {
                println!("  License:    {l}");
            }
            println!(
                "  Stars:      {}   Rust: {}% of code",
                a.meta.stars, a.meta.rust_percent
            );
            let p: Vec<_> = a.meta.platforms.iter().map(|o| o.label()).collect();
            println!("  Platforms:  {}", if p.is_empty() { "–".into() } else { p.join(", ") });
            if let Some(tested) = a.tested_summary() {
                println!("  Checked:    {tested}");
            }
            for alt in &a.manifest.alternatives_to {
                println!(
                    "  Replaces:   {} ({}){}",
                    ctx.index.incumbent_name(alt.name()),
                    alt.relation().label().to_lowercase(),
                    alt.notes_with_check().map(|n| format!(" – {n}")).unwrap_or_default()
                );
            }
            let managers: Vec<String> = a
                .manifest
                .managers()
                .into_iter()
                .map(|m| {
                    let here = if ctx.host.has(m) { " (on this computer)" } else { "" };
                    format!("{}{here}", m.label())
                })
                .collect();
            if !managers.is_empty() {
                println!("  Also from:  {}", managers.join(", "));
            }
            let installed = receipts::load(&ctx.paths, a.id());
            let step = if installed.is_some() { "Update: " } else { "Install:" };
            match install::plan_for(a, &ctx.host, &ctx.config, installed.as_ref(), &ctx.index.blocked) {
                Ok(p) => {
                    println!("  {step}    {} ({})", p.summary(), p.verification.label());
                    for n in &p.notes {
                        println!("              {n}");
                    }
                }
                Err(e) => println!("  {step}    {e}"),
            }
        }
        Command::Install { app, yes } => {
            ctx.sync(true);
            let id = ctx.app(&app)?.id().to_string();
            if let Some(r) = receipts::load(&ctx.paths, &id) {
                println!(
                    "{} is already installed. Use `rustyard update {id}`.",
                    version::titled(&r.name, &r.version)
                );
                return Ok(());
            }
            install_one(&ctx, &id, yes, "Install")?;
        }
        Command::Replace { app, retire, yes } => {
            ctx.sync(true);
            let app = ctx.app(&app)?;
            let found = oxidize::scan(&ctx.index);
            let matches: Vec<_> = found
                .iter()
                .filter_map(|f| {
                    let (_, rel, note) = f.alternatives.iter().find(|(a, ..)| a.id() == app.id())?;
                    Some((f, *rel, *note))
                })
                .collect();
            let names = replace::names(matches.iter().map(|(f, rel, _)| (*rel, f.commands.as_slice())));
            if names.is_empty() {
                bail!(
                    "nothing {} replaces was found on this computer. Use `rustyard install {}`.",
                    app.manifest.name,
                    app.id()
                );
            }
            let old = names.join(", ");
            if receipts::load(&ctx.paths, app.id()).is_none() {
                // The app's own receipt is written anew by the install.
                let own = ctx.paths.receipts.join(format!("{}.toml", app.id()));
                if receipts::unreadable(&ctx.paths).iter().any(|f| *f != own) {
                    replace::refuse_while_unreadable(&ctx.paths)?;
                }
                if !install_one(&ctx, app.id(), yes, "Install")? {
                    return Ok(());
                }
            }
            for (f, rel, note) in &matches {
                if f.commands.iter().any(|c| names.contains(c)) && (*rel == Relation::Partial || note.is_some()) {
                    println!(
                        "  {}: {}",
                        f.incumbent.name,
                        note.unwrap_or("it covers only part of what the old program does.")
                    );
                }
            }
            let (mode, question) = if retire {
                (
                    replace::Mode::Retire,
                    format!("Make {old} stop working in your terminals?"),
                )
            } else {
                (
                    replace::Mode::Redirect,
                    format!("Make {old} open {} in your terminals?", app.manifest.name),
                )
            };
            println!(
                "  The old program stays installed. Undo with `rustyard restore {}`.",
                app.id()
            );
            if confirm(&question, yes)? {
                println!("{}", replace::apply(&ctx.paths, app, &names, mode)?);
            }
        }
        Command::Restore { app } => {
            println!("{}", replace::restore(&ctx.paths, &ctx.installed_id(&app))?);
        }
        Command::InstallWith { choice: None } => {
            println!(
                "Apps are installed with: {}",
                ctx.config.install_with.map_or("direct download", Manager::label)
            );
            let keys: Vec<&str> = Manager::tools(ctx.host.managers()).iter().map(|m| m.key()).collect();
            println!(
                "You can choose: direct{}",
                keys.iter().map(|k| format!(", {k}")).collect::<String>()
            );
        }
        Command::InstallWith { choice: Some(choice) } => {
            let install_with = match choice.as_str() {
                "direct" => None,
                key => match Manager::from_key(key).filter(|m| ctx.host.has(*m)) {
                    Some(m) => Some(m),
                    None => bail!("`{key}` is not a package manager on this computer. See `rustyard install-with`."),
                },
            };
            let config = Config {
                install_with,
                ..ctx.config.clone()
            };
            config.save(&ctx.paths)?;
            match install_with {
                None => println!("New apps are downloaded directly."),
                Some(m) => println!(
                    "New apps are installed with {0}. If {0} does not have an app, it is downloaded directly; Rustyard tells you first.",
                    m.label()
                ),
            }
            println!("Apps you already have stay as they are.");
        }
        Command::AutoUpdate { app: None, .. } => {
            if ctx.config.auto_update.is_empty() {
                println!("Auto-update is off for every application. Turn it on with `rustyard auto-update <app>`.");
            }
            for id in &ctx.config.auto_update {
                println!("{id}");
            }
        }
        Command::AutoUpdate { app: Some(a), off } => {
            let id = if a == self_update::ID {
                a
            } else {
                ctx.app(&a)?.id().to_string()
            };
            let mut config = ctx.config.clone();
            if off {
                config.auto_update.remove(&id);
            } else {
                config.auto_update.insert(id.clone());
            }
            config.save(&ctx.paths)?;
            println!(
                "Auto-update is {} for {id}.{}",
                if off { "off" } else { "on" },
                if off {
                    ""
                } else {
                    " Verified portable updates install on their own; others still ask."
                }
            );
        }
        Command::Update { auto: true, .. } => {
            ctx.sync(true);
            let installed = receipts::load_all(&ctx.paths);
            let mut failed = Failed::default();
            for u in install::updates(&ctx.index, &installed) {
                if !ctx.config.auto_update.contains(&u.id) {
                    continue;
                }
                let Some(app) = ctx.index.app(&u.id) else { continue };
                let receipt = installed.iter().find(|r| r.id == u.id);
                match install::plan_for(app, &ctx.host, &ctx.config, receipt, &ctx.index.blocked) {
                    Ok(plan) if install::unattended(&plan) => {
                        match install::execute(&plan, app, &ctx.host, &ctx.paths, false, &mut |_| {}) {
                            Ok(Installed { receipt: r, note }) => {
                                println!("{} updated to {}.", r.name, version::display(&r.version));
                                warn_of(note);
                            }
                            Err(e) => failed.add(&u.name, &e),
                        }
                    }
                    Ok(_) => println!(
                        "{} {} needs your approval: run `rustyard update {}`.",
                        u.name,
                        version::display(&u.latest),
                        u.id
                    ),
                    Err(e) => failed.add(&u.name, &e),
                }
            }
            if ctx.config.auto_update.contains(self_update::ID) && self_update::available(&ctx.index, VERSION).is_some()
            {
                update_self(&ctx, true, true)?;
            }
            failed.check()?;
        }
        Command::Update { app, all, yes, .. } => {
            ctx.sync(true);
            if app.as_deref() == Some(self_update::ID) {
                return update_self(&ctx, yes, false);
            }
            let own = self_update::available(&ctx.index, VERSION).map(|r| version::display(&r.version));
            let installed = receipts::load_all(&ctx.paths);
            let updates = install::updates(&ctx.index, &installed);
            let packaged = installed.iter().any(|r| matches!(r.method, Method::Package { .. }));
            if app.is_none() && packaged {
                println!(
                    "Apps installed with a package manager are not checked here. Use `rustyard update <app>` or the package manager."
                );
            }
            let selected: Vec<_> = match (&app, all) {
                (Some(a), _) => {
                    let id = ctx.app(a)?.id().to_string();
                    let receipt = installed.iter().find(|r| r.id == id);
                    if receipt.is_some_and(|r| matches!(r.method, Method::Package { .. })) {
                        return install_one(&ctx, &id, yes, "Update").map(|_| ());
                    }
                    updates.into_iter().filter(|u| u.id == id).collect()
                }
                (None, true) => updates,
                (None, false) => {
                    if let Some(new) = own {
                        let how = self_update::how_to_update(self_update::this_program().as_deref());
                        println!("Rustyard {VERSION} → {new}. {how}");
                    }
                    if updates.is_empty() && own.is_none() {
                        println!("Everything is up to date.");
                    }
                    for u in &updates {
                        println!(
                            "{:<14} {} → {}",
                            u.id,
                            version::display(&u.installed),
                            version::display(&u.latest)
                        );
                    }
                    if !updates.is_empty() {
                        println!("Run `rustyard update --all` or `rustyard update <app>`.");
                    }
                    return Ok(());
                }
            };
            if selected.is_empty() {
                println!("Nothing to update.");
            }
            let mut failed = Failed::default();
            for u in selected {
                if let Err(e) = install_one(&ctx, &u.id, yes, "Update") {
                    failed.add(&u.name, &e);
                }
            }
            failed.check()?;
        }
        Command::Uninstall { app, yes } => {
            let id = ctx.installed_id(&app);
            let Some(r) = receipts::load(&ctx.paths, &id) else {
                bail!("`{id}` was not installed by Rustyard, so Rustyard will not remove it.");
            };
            if let Method::Package { manager, package } = &r.method {
                println!("  Command: {}", manager.command(Task::Remove, package)?.display());
            }
            if !confirm(&format!("Uninstall {}?", version::titled(&r.name, &r.version)), yes)? {
                return Ok(());
            }
            let out = install::uninstall(&r, &ctx.paths, true)?;
            println!("{} uninstalled ({} items removed).", r.name, out.removed.len());
            for k in out.kept {
                println!("  left in place, because it is not Rustyard's: {}", k.display());
            }
            if let Some(m) = out.message {
                println!("  {m}");
            }
        }
        Command::List { json } => {
            let installed = receipts::load_all(&ctx.paths);
            if json {
                return print_json(&api::List::new(&ctx.index, api::installed(&ctx.index, &installed)));
            }
            ctx.warn_pulled();
            if installed.is_empty() {
                println!("Nothing installed yet. Try `rustyard search grep`.");
            }
            let updates = install::updates(&ctx.index, &installed);
            for r in installed {
                let up = updates
                    .iter()
                    .find(|u| u.id == r.id)
                    .map(|u| format!("  (update: {})", version::display(&u.latest)))
                    .unwrap_or_default();
                println!(
                    "{:<14} {:<12} {}{up}",
                    r.id,
                    version::display(&r.version),
                    r.method.label()
                );
            }
        }
        Command::Oxidize => {
            let found = oxidize::scan(&ctx.index);
            if found.is_empty() {
                println!("No software with a listed Rust alternative was found.");
            }
            let installed = receipts::load_all(&ctx.paths);
            for f in found {
                println!("{} ({})", f.incumbent.name, f.found_at.display());
                for (app, rel, notes) in f.alternatives {
                    let state = if installed.iter().any(|r| r.id == app.id()) {
                        "installed"
                    } else if app.supports(ctx.host.platform.os) {
                        "available"
                    } else {
                        "not available here"
                    };
                    println!("  → {:<12} {:<22} {state}", app.id(), rel.label());
                    if let Some(n) = notes {
                        println!("      {n}");
                    }
                }
                if !f.partial_rust.is_empty() {
                    let ids: Vec<&str> = f.partial_rust.iter().map(|a| a.id()).collect();
                    println!("  Also partly written in Rust: {}", ids.join(", "));
                }
            }
            println!(
                "\n`rustyard replace <app>` makes the old name open the new app; `rustyard install <app>` installs a copy next to it.\nThe old program is never removed."
            );
        }
        Command::Sync => ctx.sync(false),
        Command::Path { add } => {
            println!("Programs are installed to {}", ctx.paths.bin.display());
            if pathenv::bin_on_path(&ctx.paths) {
                println!("It is on your PATH.");
            } else if add {
                println!("{}", pathenv::add_bin_to_path(&ctx.paths)?);
            } else {
                println!("It is not on your PATH. Run `rustyard path --add` to add it.");
            }
        }
    }
    Ok(())
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

pub(crate) fn local_detail(ctx: &Ctx, a: &registry::App) -> api::LocalDetail {
    let installed = receipts::load(&ctx.paths, a.id());
    let plan = install::plan_for(a, &ctx.host, &ctx.config, installed.as_ref(), &ctx.index.blocked);
    api::LocalDetail {
        app: api::detail(&ctx.index, a),
        this_computer: api::OnThisComputer {
            installed: installed.map(|r| r.version),
            unavailable: plan.as_ref().err().map(|e| e.to_string()),
            plan: plan.ok().map(|p| api::plan(&p)),
        },
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(n - 1).collect();
        t.push('…');
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustyard_core::registry::bundled;

    /// `install::remove` runs no uninstaller for `Method::Assisted`.
    #[test]
    fn the_help_says_which_apps_self_uninstall_leaves() {
        use clap::CommandFactory;
        let cli = Cli::command();
        let uninstall = cli
            .find_subcommand("self")
            .and_then(|s| s.find_subcommand("uninstall"))
            .unwrap();
        let apps = uninstall.get_arguments().find(|a| a.get_id() == "apps").unwrap();
        let help = apps.get_help().unwrap().to_string();
        assert!(
            help.contains("except those that came with an installer of their own"),
            "{help}"
        );
    }

    #[test]
    fn installed_id_accepts_what_install_accepts() {
        let dir = std::env::temp_dir().join(format!("rustyard-test-installed-id-{}", std::process::id()));
        let paths = Paths::under(dir.clone());
        let index = Index::parse(bundled().as_bytes()).unwrap();
        let id = |name| installed_id(&paths, &index, name, Os::Linux);
        // `rustyard install rg` installs ripgrep, so `uninstall rg` must find it.
        assert_eq!(id("rg"), "ripgrep");
        assert_eq!(id("ripgrep"), "ripgrep");
        assert_eq!(id("gone-from-registry"), "gone-from-registry");

        // An installed app called `rg` is not ripgrep.
        let r = receipts::Receipt {
            id: "rg".into(),
            name: "rg".into(),
            version: "1".into(),
            method: Method::Managed {
                format: rustyard_core::assets::Format::Zip,
            },
            source: String::new(),
            verification: receipts::Verification::Unverified,
            installed_at: 0,
            files: Vec::new(),
            executables: Vec::new(),
            launch: None,
            gui: false,
            replaces: Vec::new(),
            copies: Default::default(),
            sha256: None,
        };
        receipts::save(&paths, &r).unwrap();
        assert_eq!(id("rg"), "rg");
        std::fs::remove_dir_all(dir).ok();
    }
}
