use std::path::Path;
use std::process::Command;

pub fn run(root: &Path, version: &str) -> Result<(), String> {
    if !is_version(version) {
        return Err(format!("not a version: {version}"));
    }
    rewrite(&root.join("Cargo.toml"), |text| with_workspace_version(text, version))?;
    rewrite(&root.join("server.json"), |text| with_server_version(text, version))?;

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(["update", "--workspace", "--quiet"])
        .current_dir(root)
        .status()
        .map_err(|e| format!("cargo update: {e}"))?;
    if !status.success() {
        return Err(format!("cargo update --workspace failed: {status}"));
    }
    Ok(())
}

fn rewrite(path: &Path, change: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let updated = change(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    std::fs::write(path, updated).map_err(|e| format!("{}: {e}", path.display()))
}

fn with_server_version(server: &str, version: &str) -> Result<String, String> {
    let mut replaced = false;
    let mut out = String::with_capacity(server.len());
    for line in server.split_inclusive('\n') {
        let value = line
            .strip_prefix("  \"version\": \"")
            .and_then(|rest| rest.split_once('"'));
        if !replaced && let Some((_, after)) = value {
            out.push_str(&format!("  \"version\": \"{version}\"{after}"));
            replaced = true;
        } else {
            out.push_str(line);
        }
    }
    if replaced {
        Ok(out)
    } else {
        Err("no top-level `\"version\": \"...\"` line".into())
    }
}

fn is_version(version: &str) -> bool {
    let (core, prerelease) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let numbers: Vec<&str> = core.split('.').collect();
    numbers.len() == 3
        && numbers
            .iter()
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && prerelease.is_none_or(|pre| {
            !pre.is_empty() && pre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        })
}

fn with_workspace_version(manifest: &str, version: &str) -> Result<String, String> {
    let mut in_section = false;
    let mut replaced = false;
    let mut out = String::with_capacity(manifest.len());
    for line in manifest.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_section = trimmed == "[workspace.package]";
        }
        let value = line.strip_prefix("version = \"").and_then(|rest| rest.split_once('"'));
        if in_section
            && !replaced
            && let Some((_, after)) = value
        {
            out.push_str(&format!("version = \"{version}\"{after}"));
            replaced = true;
        } else {
            out.push_str(line);
        }
    }
    if replaced {
        Ok(out)
    } else {
        Err("Cargo.toml has no `version = \"...\"` line under [workspace.package]".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_releases_and_prereleases() {
        for v in ["0.15.0", "1.2.3", "10.0.0-beta.1", "1.0.0-rc-1", "01.2.3"] {
            assert!(is_version(v), "{v}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_version() {
        for v in [
            "",
            "1.2",
            "1.2.3.4",
            "v1.2.3",
            "1.2.3-",
            "1.2.3+build",
            "1.2.3-beta_1",
            "1..3",
            " 1.2.3",
            "1.2.3\n",
        ] {
            assert!(!is_version(v), "{v:?}");
        }
    }

    #[test]
    fn sets_only_the_workspace_package_version() {
        let manifest = "[workspace]\nmembers = []\n\n[workspace.package]\nversion = \"0.15.0\"\nedition = \"2024\"\n\n[workspace.dependencies]\nfoo = { version = \"1\" }\n";
        let updated = with_workspace_version(manifest, "0.16.0").unwrap();
        assert_eq!(updated, manifest.replace("0.15.0", "0.16.0"));
    }

    #[test]
    fn keeps_windows_line_endings() {
        let updated = with_workspace_version("[workspace.package]\r\nversion = \"1.0.0\"\r\n", "2.0.0").unwrap();
        assert_eq!(updated, "[workspace.package]\r\nversion = \"2.0.0\"\r\n");
    }

    #[test]
    fn keeps_the_rest_of_the_line() {
        let updated =
            with_workspace_version("[workspace.package]\nversion = \"1.0.0\" # set by CI\n", "2.0.0").unwrap();
        assert_eq!(updated, "[workspace.package]\nversion = \"2.0.0\" # set by CI\n");
    }

    #[test]
    fn sets_only_the_top_level_server_version() {
        let server = "{\n  \"name\": \"x\",\n  \"version\": \"0.15.0\",\n  \"packages\": [\n    {\n      \"version\": \"0.15.0\"\n    }\n  ]\n}\n";
        let updated = with_server_version(server, "0.24.0").unwrap();
        assert_eq!(updated, server.replacen("0.15.0", "0.24.0", 1));
    }

    #[test]
    fn fails_without_a_server_version() {
        assert!(with_server_version("{\n  \"name\": \"x\"\n}\n", "1.0.0").is_err());
    }

    #[test]
    fn fails_without_a_workspace_version() {
        assert!(with_workspace_version("[package]\nversion = \"1.0.0\"\n", "2.0.0").is_err());
    }
}
