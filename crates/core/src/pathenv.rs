//! Putting Rustyard's bin directory on the user's PATH, only when the user
//! asks. Windows: the per-user `Path` registry value (kept as REG_EXPAND_SZ).
//! Unix: one marked line appended to the login shell profile.

use crate::paths::Paths;
use crate::{Result, bail};
use std::path::Path;

pub fn bin_on_path(paths: &Paths) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| same_dir(&d, &paths.bin)))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['/', '\\']).to_lowercase();
    if cfg!(windows) { norm(a) == norm(b) } else { a == b }
}

const MARKER: &str = "# Added by Rustyard";

/// Returns a sentence describing what changed.
pub fn add_bin_to_path(paths: &Paths) -> Result<String> {
    let bin = paths.bin.to_string_lossy().into_owned();
    if cfg!(windows) {
        if bin.contains(['\'', '"', ';', '`', '$']) {
            bail!("the bin directory path contains characters Rustyard will not write into PATH");
        }
        // Read the raw (unexpanded) value, append, write back as
        // ExpandString, then set and clear a dummy variable so Windows
        // broadcasts the change to new terminals.
        let script = format!(
            "$k = Get-Item 'HKCU:\\Environment'; \
             $p = $k.GetValue('Path', '', 'DoNotExpandEnvironmentNames'); \
             if (($p -split ';') -notcontains '{bin}') {{ \
               $n = if ($p) {{ $p.TrimEnd(';') + ';{bin}' }} else {{ '{bin}' }}; \
               Set-ItemProperty -Path 'HKCU:\\Environment' -Name Path -Value $n -Type ExpandString; \
               [Environment]::SetEnvironmentVariable('RUSTYARD_PATH_REFRESH', '1', 'User'); \
               [Environment]::SetEnvironmentVariable('RUSTYARD_PATH_REFRESH', $null, 'User') }}"
        );
        let ok = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()?
            .success();
        if !ok {
            bail!("could not update the user PATH");
        }
        return Ok(format!(
            "Added {bin} to your user PATH. Newly opened terminals will find installed programs."
        ));
    }
    let home = dirs::home_dir().ok_or_else(|| crate::Error::new("no home directory"))?;
    let mut files = vec![home.join(".profile")];
    if cfg!(target_os = "macos") || std::env::var("SHELL").is_ok_and(|s| s.ends_with("zsh")) {
        files.push(home.join(".zprofile"));
    }
    if std::env::var("SHELL").is_ok_and(|s| s.ends_with("bash")) && home.join(".bash_profile").exists() {
        files.push(home.join(".bash_profile"));
    }
    let quoted = bin.replace('"', "\\\"");
    let line = format!("\n{MARKER}\nexport PATH=\"{quoted}:$PATH\"\n");
    let mut changed = Vec::new();
    for f in files {
        let existing = std::fs::read_to_string(&f).unwrap_or_default();
        if existing.contains(MARKER) {
            continue;
        }
        use std::io::Write;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&f)?
            .write_all(line.as_bytes())?;
        changed.push(f.display().to_string());
    }
    Ok(if changed.is_empty() {
        "Your shell profile already adds Rustyard's bin directory to PATH.".into()
    } else {
        format!(
            "Added {bin} to PATH in {}. Open a new terminal (or log in again) to use it.",
            changed.join(", ")
        )
    })
}
