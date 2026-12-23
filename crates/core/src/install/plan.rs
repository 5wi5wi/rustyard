use super::*;
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone)]
pub struct Host {
    pub platform: Platform,
    pub dpkg: bool,
    pub rpm: bool,
    /// Looked up on first use: searching PATH for every manager costs tens of
    /// milliseconds, and most commands only need the platform. Clones share
    /// the answer.
    managers: Arc<OnceLock<Vec<Manager>>>,
}

impl Host {
    pub fn detect() -> Option<Host> {
        let platform = Platform::current()?;
        let linux = platform.os == Os::Linux;
        let dpkg = linux && which("dpkg").is_some();
        Some(Host {
            platform,
            dpkg,
            rpm: linux && !dpkg && which("rpm").is_some(),
            managers: Arc::default(),
        })
    }

    /// A host with these package managers and nothing else to look up.
    pub fn with_managers(platform: Platform, managers: Vec<Manager>) -> Host {
        Host {
            platform,
            dpkg: false,
            rpm: false,
            managers: Arc::new(OnceLock::from(managers)),
        }
    }

    /// The package managers on this computer, all of them.
    pub fn managers(&self) -> &[Manager] {
        self.managers.get_or_init(|| Manager::detect(self.platform.os))
    }

    /// Whether the program behind a manager is on this computer.
    pub fn has(&self, manager: Manager) -> bool {
        self.managers().iter().any(|m| m.same_tool(manager))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub id: String,
    pub name: String,
    /// For a package manager, the newest release Rustyard knows of: the
    /// manager decides which version it installs.
    pub version: String,
    pub action: Action,
    /// The verification the plan expects to achieve.
    pub verification: Verification,
    /// Things the user should know before approving.
    pub notes: Vec<String>,
    /// The OS will ask for an administrator password.
    pub elevated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Download {
        url: String,
        file_name: String,
        size: u64,
        format: Format,
        check: Check,
    },
    Package {
        manager: Manager,
        package: String,
        job: PackageJob,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageJob {
    Install,
    /// The manager already installed it for Rustyard; get its newest version.
    Update,
    /// The manager installed it without Rustyard. Rustyard takes it over as
    /// it is and runs nothing.
    Adopt,
}

impl PackageJob {
    /// The command to run; none to take over what is already there.
    pub fn task(self) -> Option<Task> {
        match self {
            PackageJob::Install => Some(Task::Install),
            PackageJob::Update => Some(Task::Update),
            PackageJob::Adopt => None,
        }
    }
}

/// Ways to verify a download, strongest first.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Check {
    pub pinned: Option<String>,
    /// URL of a publisher checksum file, and whether it covers a single file.
    pub checksum_file: Option<(String, bool)>,
    /// GitHub's `sha256:<hex>` asset digest.
    pub digest: Option<String>,
    pub pulled: Vec<Block>,
}

impl Check {
    pub(super) fn refuse_pulled(&self, name: &str, sha256: &str) -> Result<()> {
        match self.pulled.iter().find(|b| b.covers(&b.app, None, Some(sha256))) {
            Some(b) => Err(pulled_error(name, b)),
            None => Ok(()),
        }
    }
}

fn pulled_error(what: &str, b: &Block) -> Error {
    Error::new(format!("{what} was pulled from Rustyard on {}: {}", b.date, b.reason))
}

impl Plan {
    /// SHA-256 (hex) of the file to download, when it is known.
    pub fn sha256(&self) -> Option<&str> {
        let Action::Download { check, .. } = &self.action else {
            return None;
        };
        check
            .digest
            .as_deref()
            .and_then(crate::virustotal::sha256_of)
            .or(check.pinned.as_deref())
    }

    /// VirusTotal's page for the file to download.
    pub fn virustotal_url(&self) -> Option<String> {
        self.sha256().map(crate::virustotal::report_url)
    }

    /// What to tell someone about to install a new project, as text lines
    /// ending with the VirusTotal link. Empty for other apps.
    pub fn new_project_warning(&self, app: &crate::registry::App) -> Vec<String> {
        let mut lines = app.new_project_warning(self.sha256(), crate::policy::now_secs());
        if !lines.is_empty()
            && let Some(url) = self.virustotal_url()
        {
            lines.push(format!("Check the file on VirusTotal before installing: {url}"));
        }
        lines
    }

    /// One line for confirmation dialogs.
    pub fn summary(&self) -> String {
        match &self.action {
            Action::Download {
                format,
                file_name,
                size,
                url,
                ..
            } => {
                let host = url.split('/').nth(2).unwrap_or(url);
                let mb = if *size > 0 {
                    format!(" ({:.1} MB)", *size as f64 / 1_048_576.0)
                } else {
                    String::new()
                };
                if format.is_managed() {
                    format!("Download {file_name}{mb} from {host} and install it for your user account.")
                } else {
                    format!("Download {file_name}{mb} from {host} and open it in the system installer.")
                }
            }
            Action::Package { manager, package, job } => match job {
                PackageJob::Install => format!("Install `{package}` with {}.", manager.label()),
                PackageJob::Update => format!("Ask {} to update `{package}`.", manager.label()),
                PackageJob::Adopt => format!(
                    "Keep `{package}` as {} installed it and manage it from Rustyard. Nothing is reinstalled.",
                    manager.label()
                ),
            },
        }
    }

    /// The exact command that will run, when a package manager does the work.
    pub fn command(&self) -> Option<String> {
        match &self.action {
            Action::Package { manager, package, job } => {
                let cmd = manager.command(job.task()?, package);
                Some(cmd.map_or_else(|e| e.to_string(), |c| c.display()))
            }
            Action::Download { .. } => None,
        }
    }

    pub fn method_label(&self) -> String {
        match &self.action {
            Action::Download { format, .. } => format.label().to_string(),
            Action::Package { manager, .. } => manager.label().to_string(),
        }
    }

    /// Rustyard takes over what a package manager installed without it.
    pub fn adopts(&self) -> bool {
        matches!(
            self.action,
            Action::Package {
                job: PackageJob::Adopt,
                ..
            }
        )
    }

    /// Rustyard completes the installation by itself.
    pub fn is_automatic(&self) -> bool {
        match &self.action {
            Action::Download { format, .. } => format.is_managed(),
            Action::Package { .. } => true,
        }
    }
}

pub(crate) fn download_action(
    assets: &[Asset],
    asset: &Asset,
    format: Format,
    notes: &mut Vec<String>,
) -> (Action, Verification) {
    let mut check = Check::default();
    if let Some(c) = assets::checksum_candidates(assets, &asset.name).first() {
        // Only `<asset>.sha256` may be a bare hash. A file named after the
        // stem (`tool-x86_64-pc-windows-msvc.sha256` for the `.zip`) can hash
        // something else, such as the program inside, so its line must name
        // the asset.
        let single = c.name.to_lowercase().starts_with(&asset.name.to_lowercase());
        check.checksum_file = Some((c.url.clone(), single));
    }
    check.digest = asset.digest.clone().filter(|d| d.starts_with("sha256:"));
    if let Some(sig) = assets::signature_for(assets, &asset.name) {
        notes.push(format!(
            "The project also publishes a signature ({}); Rustyard verifies checksums, not signatures.",
            sig.name
        ));
    }
    let verification = if check.checksum_file.is_some() {
        Verification::PublisherChecksum
    } else if check.digest.is_some() {
        Verification::GithubDigest
    } else {
        Verification::Unverified
    };
    let action = Action::Download {
        url: asset.url.clone(),
        file_name: asset.name.clone(),
        size: asset.size,
        format,
        check,
    };
    (action, verification)
}

pub(super) fn finish(
    app: &App,
    version: String,
    action: Action,
    verification: Verification,
    mut notes: Vec<String>,
) -> Plan {
    let elevated = match &action {
        Action::Package { manager, .. } => manager.needs_pkexec(),
        Action::Download { format, .. } => matches!(format, Format::Pkg | Format::Deb | Format::Rpm),
    };
    if let Action::Download { format, .. } = &action
        && !format.is_managed()
    {
        notes.push(format!(
            "This is a {}. Rustyard verifies and opens it; you finish the installation in the installer, \
                 and uninstall it from your system settings.",
            format.label()
        ));
    }
    if let Action::Package {
        manager: Manager::Cargo,
        job: PackageJob::Install,
        ..
    } = &action
    {
        notes.push("Cargo compiles it from source on this computer. This can take several minutes.".into());
    }
    Plan {
        id: app.manifest.id.clone(),
        name: app.manifest.name.clone(),
        version,
        action,
        verification,
        notes,
        elevated,
    }
}

/// Whether a manager on this computer can deliver a package.
pub(super) type Offers<'a> = &'a dyn Fn(Manager, &str) -> bool;

/// The receipt records the newest release Rustyard knows of, so the Updates
/// page can tell when the manager may have a newer one.
fn package(app: &App, manager: Manager, package: &str, update: bool, mut notes: Vec<String>) -> Plan {
    let version = app.meta.latest_version.clone().unwrap_or_default();
    if update {
        notes.push(format!(
            "{} installs the newest version it has, which can be older than {} for a while after a release.",
            manager.label(),
            version::display(&version)
        ));
    }
    let action = Action::Package {
        manager,
        package: package.to_string(),
        job: if update {
            PackageJob::Update
        } else {
            PackageJob::Install
        },
    };
    finish(app, version, action, Verification::PackageManager, notes)
}

/// Crates can be fetched on every system, also when the program is not made
/// for it.
fn wrong_system(app: &App, host: &Host, m: Manager) -> bool {
    matches!(m, Manager::Cargo | Manager::CargoBinstall)
        && !app.meta.platforms.is_empty()
        && !app.supports(host.platform.os)
}

/// Install with the manager the user chose, or say why that cannot be done.
fn chosen_plan(app: &App, host: &Host, choice: Manager, offers: Offers) -> std::result::Result<Plan, String> {
    let label = choice.label();
    let name = &app.manifest.name;
    let here: Vec<Manager> = host
        .managers()
        .iter()
        .copied()
        .filter(|m| m.same_tool(choice))
        .collect();
    if here.is_empty() {
        return Err(format!("{label} is not on this computer."));
    }
    let mut listed: Vec<(Manager, &str)> = here
        .into_iter()
        .filter_map(|m| Some((m, app.manifest.package(m)?)))
        .collect();
    // Homebrew's casks are the real Mac apps, with a window and an icon.
    listed.sort_by_key(|(m, _)| app.manifest.gui != (*m == Manager::HomebrewCask));
    if wrong_system(app, host, choice) {
        return Err(format!("{name} is not made for {}.", host.platform.os.label()));
    }
    if listed.is_empty() {
        return Err(format!("Rustyard knows of no {label} package for {name}."));
    }
    listed
        .into_iter()
        .find(|(m, pkg)| offers(*m, pkg))
        .map(|(m, pkg)| package(app, m, pkg, false, Vec::new()))
        .ok_or_else(|| format!("{label} on this computer does not have {name}."))
}

fn package_plan(app: &App, host: &Host, offers: Offers) -> Option<Plan> {
    for &m in Manager::preference(host.platform.os) {
        if !host.managers().contains(&m) || wrong_system(app, host, m) {
            continue;
        }
        // Only ids from the registry: the crate with the name in the project's
        // Cargo.toml can be someone else's.
        if let Some(pkg) = app.manifest.package(m).filter(|p| offers(m, p)) {
            let why = "No direct download fits this computer.".to_string();
            return Some(package(app, m, pkg, false, vec![why]));
        }
    }
    None
}

/// Decide how to install `app` on this machine; makes no changes. Refuses what
/// maintainers pulled: `blocked` is the index's list.
pub fn plan(app: &App, host: &Host, config: &Config, blocked: &[Block]) -> Result<Plan> {
    if let Some(b) = blocked.iter().find(|b| b.app == app.id() && b.whole_app()) {
        return Err(pulled_error(&app.manifest.name, b));
    }
    let mut p = plan_with(app, host, config, &|m, pkg| m.offers(pkg))?;
    if let (Action::Download { .. }, Some(test)) = (&p.action, app.tested_on(host.platform))
        && test.outcome == crate::compat::Outcome::Fails
    {
        p.notes.push(test.note());
    }
    let p = adopt_if_present(p, &|m, pkg| m.has_installed(pkg));
    refuse_pulled(app, p, blocked)
}

/// Installing what the manager already has would fail, or upgrade something
/// the user set up. Rustyard offers to take it over as it is instead.
pub(super) fn adopt_if_present(mut p: Plan, present: Offers) -> Plan {
    if let Action::Package {
        manager,
        package,
        job: job @ PackageJob::Install,
    } = &mut p.action
        && present(*manager, package)
    {
        *job = PackageJob::Adopt;
        p.elevated = false;
        let label = manager.label();
        p.notes = vec![format!(
            "{} is already installed with {label}, but not by Rustyard. From now on Rustyard updates and \
             uninstalls it through {label}.",
            p.name
        )];
    }
    p
}

/// Take over an app a package manager installed without Rustyard, also when
/// Rustyard itself would download the app directly.
pub fn adopt(app: &App, found: &Present, blocked: &[Block]) -> Result<Plan> {
    let p = package(app, found.manager, &found.package, false, Vec::new());
    refuse_pulled(app, adopt_if_present(p, &|_, _| true), blocked)
}

fn refuse_pulled(app: &App, mut p: Plan, blocked: &[Block]) -> Result<Plan> {
    let name = version::titled(&app.manifest.name, &p.version);
    if let Some(b) = blocked
        .iter()
        .find(|b| b.covers(app.id(), Some(&p.version), p.sha256()))
    {
        return Err(pulled_error(&name, b));
    }
    if let Action::Download { check, .. } = &mut p.action {
        check.pulled = blocked
            .iter()
            .filter(|b| b.app == app.id() && !b.sha256.is_empty())
            .cloned()
            .collect();
    }
    Ok(p)
}

/// Like [`plan`], or how to update `app` if it is already installed. The
/// receipt decides that, not the settings: an application stays with
/// whatever installed it.
pub fn plan_for(
    app: &App,
    host: &Host,
    config: &Config,
    installed: Option<&Receipt>,
    blocked: &[Block],
) -> Result<Plan> {
    let Some(r) = installed else {
        return plan(app, host, config, blocked);
    };
    if let Method::Package {
        manager, package: pkg, ..
    } = &r.method
    {
        if !host.managers().contains(manager) {
            bail!(
                "{} was installed with {}, which is not available on this computer.",
                r.name,
                manager.label()
            );
        }
        // A pulled application is not updated through its package manager either.
        return refuse_pulled(app, package(app, *manager, pkg, true, Vec::new()), blocked);
    }
    let direct = Config {
        install_with: None,
        use_package_managers: false,
        ..config.clone()
    };
    let p = plan(app, host, &direct, blocked)?;
    if let Action::Package { manager, .. } = &p.action {
        bail!(
            "{} was downloaded directly, but new versions now come from {}. To switch, uninstall it and install it again.",
            r.name,
            manager.label()
        );
    }
    Ok(p)
}

pub(super) fn plan_with(app: &App, host: &Host, config: &Config, offers: Offers) -> Result<Plan> {
    if app.manifest.kind != Kind::Application {
        let crate_name = app.meta.crate_name.as_deref().unwrap_or(app.id());
        bail!(
            "{} is a {}, not an application. Add it to a Rust project with `cargo add {crate_name}`.",
            app.manifest.name,
            app.manifest.kind.label().to_lowercase()
        );
    }
    let Some(choice) = config.install_with else {
        return default_plan(app, host, config, offers);
    };
    let why = match chosen_plan(app, host, choice, offers) {
        Ok(p) => return Ok(p),
        Err(why) => why,
    };
    let mut p = default_plan(app, host, config, offers).map_err(|e| Error::new(format!("{why} {e}")))?;
    let instead = match &p.action {
        Action::Download { .. } => "It will be downloaded directly instead.".to_string(),
        Action::Package { manager, .. } => format!("It will be installed with {} instead.", manager.label()),
    };
    p.notes.insert(0, format!("{why} {instead}"));
    Ok(p)
}

/// A direct download if one fits, else a package manager.
fn default_plan(app: &App, host: &Host, config: &Config, offers: Offers) -> Result<Plan> {
    let os = host.platform.os;
    let mut notes = Vec::new();

    let ov = app.manifest.install.get(&os);
    let filter = match ov {
        None => Filter {
            allow_deb: host.dpkg,
            allow_rpm: host.rpm,
            ..Filter::default()
        },
        Some(ov) => match ov.source().map_err(Error::new)? {
            Source::Package(m) => {
                if !host.managers().contains(&m) {
                    bail!(
                        "On {} {} is installed with {}, which is not available on this computer.",
                        os.label(),
                        app.manifest.name,
                        m.label()
                    );
                }
                return Ok(package(app, m, ov.package.as_deref().unwrap_or_default(), false, notes));
            }
            Source::Url(format) => {
                let url = ov.url.clone().unwrap_or_default();
                let check = Check {
                    pinned: ov.sha256.clone(),
                    ..Check::default()
                };
                let verification = if check.pinned.is_some() {
                    Verification::RegistryPin
                } else {
                    Verification::Unverified
                };
                let action = Action::Download {
                    file_name: url_file_name(&url).to_string(),
                    url,
                    size: 0,
                    format,
                    check,
                };
                let v = app.meta.latest_version.clone().unwrap_or_else(|| "latest".into());
                return Ok(finish(app, v, action, verification, notes));
            }
            Source::Release(format) => Filter {
                pattern: ov.asset_pattern.as_deref(),
                arches: &ov.arches,
                format,
                allow_deb: host.dpkg,
                allow_rpm: host.rpm,
            },
        },
    };

    let version = app.meta.latest_version.clone().unwrap_or_default();
    let assets = &app.meta.assets;
    let failure = match assets::resolve(assets, host.platform, filter) {
        Resolution::Selected {
            asset,
            format,
            emulated,
        } => {
            if emulated {
                notes.push(format!(
                    "No native {} build is published; this one runs under emulation.",
                    host.platform
                ));
            }
            let (action, verification) = download_action(assets, asset, format, &mut notes);
            return Ok(finish(app, version, action, verification, notes));
        }
        // The registry's own pattern is wrong; a maintainer has to fix it.
        Resolution::Ambiguous(c) if ov.is_some() => bail!(
            "The registry entry for {} matches {} files for {}; it needs a more specific asset_pattern.",
            app.manifest.name,
            c.len(),
            host.platform
        ),
        Resolution::Ambiguous(c) => format!(
            "its latest release has {} files that could fit {} and Rustyard will not guess between them",
            c.len(),
            host.platform
        ),
        // A route in the registry names the source: nothing else is tried.
        // Apps that should fall back to package managers leave the route out.
        Resolution::NoMatch(why) if ov.is_some() => bail!("{} cannot be installed here: {why}.", app.manifest.name),
        // A release without this system's file: a package manager may still
        // have the app.
        Resolution::NoMatch(why) => why,
    };
    if config.use_package_managers
        && let Some(p) = package_plan(app, host, offers)
    {
        return Ok(p);
    }
    bail!("{} cannot be installed automatically: {failure}.", app.manifest.name)
}
