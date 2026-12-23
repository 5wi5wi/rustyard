use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::checksums::{sha256, write_sha256_file};
use crate::programs::find_in_path;

const NFPM_VERSION: &str = "2.49.2";
const NFPM_SHA256_X86_64: &str = "494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15";
const NFPM_SHA256_ARM64: &str = "c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde";

type Result<T = ()> = std::result::Result<T, String>;

pub fn run(root: &Path, tag: &str, target: &str, binary: &Path, out: &Path) -> Result {
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let (deb_arch, rpm_arch) = match target {
        "x86_64-unknown-linux-gnu" => ("amd64", "x86_64"),
        "aarch64-unknown-linux-gnu" => ("arm64", "aarch64"),
        _ => return Err(format!("no Linux packages for {target}")),
    };
    std::fs::create_dir_all(out).map_err(|e| at(out, e))?;
    let out = out.canonicalize().map_err(|e| at(out, e))?;
    let root = root.canonicalize().map_err(|e| at(root, e))?;

    let stage = root.join("target").join("nfpm");
    std::fs::create_dir_all(&stage).map_err(|e| at(&stage, e))?;
    stage_program(binary, &stage.join("rustyard"))?;

    let nfpm = match find_in_path("nfpm") {
        Some(nfpm) => nfpm,
        None => download_nfpm(&stage)?,
    };

    let changelog = changelog(version, tag, &utc_timestamp(SystemTime::now()));
    write(&stage.join("changelog.yml"), changelog.as_bytes())?;

    for packager in ["deb", "rpm"] {
        let status = Command::new(&nfpm)
            .args([
                "package",
                "--config",
                "packaging/nfpm.yaml",
                "--packager",
                packager,
                "--target",
            ])
            .arg(format!("{}/", out.display()))
            .env("RUSTYARD_VERSION", version)
            .env("RUSTYARD_ARCH", deb_arch)
            .current_dir(&root)
            .status()
            .map_err(|e| format!("{}: {e}", nfpm.display()))?;
        if !status.success() {
            return Err(format!("nfpm package --packager {packager} failed: {status}"));
        }
    }

    for name in [
        format!("rustyard_{version}-1_{deb_arch}.deb"),
        format!("rustyard-{version}-1.{rpm_arch}.rpm"),
    ] {
        let package = out.join(&name);
        if !package.is_file() {
            return Err(format!("nfpm did not write {name}"));
        }
        write_sha256_file(&package)?;
    }
    Ok(())
}

fn stage_program(binary: &Path, staged: &Path) -> Result {
    std::fs::copy(binary, staged).map_err(|e| at(binary, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755)).map_err(|e| at(staged, e))?;
    }
    Ok(())
}

fn download_nfpm(stage: &Path) -> Result<PathBuf> {
    let (arch, expected) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => ("x86_64", NFPM_SHA256_X86_64),
        ("linux", "aarch64") => ("arm64", NFPM_SHA256_ARM64),
        _ => {
            return Err(format!(
                "install nfpm {NFPM_VERSION} (https://nfpm.goreleaser.com) and run again"
            ));
        }
    };
    let name = format!("nfpm_{NFPM_VERSION}_Linux_{arch}.tar.gz");
    let tarball = stage.join(&name);
    let url = format!("https://github.com/goreleaser/nfpm/releases/download/v{NFPM_VERSION}/{name}");
    let status = Command::new("curl")
        .args(["-fsSLo"])
        .arg(&tarball)
        .arg(&url)
        .status()
        .map_err(|e| format!("curl: {e}"))?;
    if !status.success() {
        return Err(format!("could not download {url}: curl {status}"));
    }

    let bytes = read(&tarball)?;
    if sha256(&bytes) != expected {
        return Err(format!("{name}: the SHA-256 checksum does not match"));
    }
    let nfpm = stage.join("nfpm");
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes.as_slice()));
    for entry in archive.entries().map_err(|e| format!("{name}: {e}"))? {
        let mut entry = entry.map_err(|e| format!("{name}: {e}"))?;
        if entry.path().is_ok_and(|path| path == Path::new("nfpm")) {
            entry.unpack(&nfpm).map_err(|e| at(&nfpm, e))?;
            return Ok(nfpm);
        }
    }
    Err(format!("{name} holds no nfpm program"))
}

fn changelog(version: &str, tag: &str, date: &str) -> String {
    format!(
        "- semver: {version}-1
  date: {date}
  packager: Mikkel Skretteberg <mikkel@mskre.no>
  deb:
    urgency: medium
    distributions:
      - stable
  changes:
    - note: Release notes at https://github.com/rustyardorg/rustyard/releases/tag/{tag}
"
    )
}

fn utc_timestamp(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, of_day) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60
    )
}

// EXTERNAL: https://howardhinnant.github.io/date_algorithms.html#civil_from_days
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

fn at(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| at(path, e))
}

fn write(path: &Path, bytes: &[u8]) -> Result {
    std::fs::write(path, bytes).map_err(|e| at(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn formats_utc_timestamps() {
        let at = |secs| utc_timestamp(UNIX_EPOCH + Duration::from_secs(secs));
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(at(1_797_637_199), "2026-12-18T23:39:59Z");
        assert_eq!(at(4_107_542_400), "2100-03-01T00:00:00Z");
    }

    #[test]
    fn writes_the_changelog_nfpm_reads() {
        let text = changelog("0.16.0", "v0.16.0", "2026-12-18T12:00:00Z");
        assert!(text.starts_with("- semver: 0.16.0-1\n  date: 2026-12-18T12:00:00Z\n"));
        assert!(text.ends_with("releases/tag/v0.16.0\n"));
    }

    #[test]
    fn refuses_targets_without_packages() {
        let err = run(
            Path::new("."),
            "v1.0.0",
            "x86_64-apple-darwin",
            Path::new("x"),
            Path::new("y"),
        );
        assert_eq!(err, Err("no Linux packages for x86_64-apple-darwin".to_string()));
    }
}
