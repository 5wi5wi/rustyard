use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::checksums::write_sha256_file;

type Result<T = ()> = std::result::Result<T, String>;

pub fn run(root: &Path, version: &str, arm: &Path, intel: &Path, out: &Path) -> Result {
    let plain = version.strip_prefix('v').unwrap_or(version);
    // lipo skips an input that does not exist and still succeeds, which would make a
    // one-architecture app.
    for (arch, binary) in [("aarch64", arm), ("x86_64", intel)] {
        if !binary.is_file() {
            return Err(format!("no {arch} binary at {}", binary.display()));
        }
    }
    let work = WorkDir::new()?;
    let app = work.0.join("Rustyard.app");
    let contents = app.join("Contents");
    create_dir(&contents.join("MacOS"))?;
    create_dir(&contents.join("Resources"))?;

    tool("lipo")
        .args(["-create", "-output"])
        .arg(contents.join("MacOS/rustyard"))
        .args([arm, intel])
        .run()?;

    let iconset = work.0.join("Rustyard.iconset");
    create_dir(&iconset)?;
    let logo = root.join("crates/rustyard/assets/logo-256.png");
    for (name, pixels) in icon_sizes() {
        let size = pixels.to_string();
        tool("sips")
            .args(["-z", &size, &size])
            .arg(&logo)
            .arg("--out")
            .arg(iconset.join(name))
            .quiet()
            .run()?;
    }
    tool("iconutil")
        .args(["-c", "icns"])
        .arg(&iconset)
        .arg("-o")
        .arg(contents.join("Resources/Rustyard.icns"))
        .run()?;

    let plist = contents.join("Info.plist");
    std::fs::write(&plist, info_plist(plain)).map_err(|e| at(&plist, e))?;
    tool("plutil").arg("-lint").arg(&plist).quiet().run()?;

    match env("MACOS_SIGN_IDENTITY") {
        None => {
            tool("codesign").args(["--force", "--sign", "-"]).arg(&app).run()?;
            tool("codesign").args(["--verify", "--strict"]).arg(&app).run()?;
            eprintln!("Ad-hoc signed, not notarized.");
        }
        Some(identity) => sign_and_notarize(&app, &identity, &work.0)?,
    }

    std::fs::create_dir_all(out).map_err(|e| at(out, e))?;
    let asset = out.join(format!("Rustyard-{version}-macos-universal.zip"));
    tool("ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(&app)
        .arg(&asset)
        .run()?;
    write_sha256_file(&asset)?;
    println!("{}", asset.display());
    Ok(())
}

fn sign_and_notarize(app: &Path, identity: &str, work: &Path) -> Result {
    // Hardened runtime and a secure timestamp: notarization requires both.
    let mut sign = tool("codesign");
    sign.args(["--force", "--options", "runtime", "--timestamp", "--sign", identity]);
    if let Some(keychain) = env("MACOS_KEYCHAIN") {
        sign.args(["--keychain", &keychain]);
    }
    sign.arg(app).run()?;
    tool("codesign")
        .args(["--verify", "--strict", "--deep", "--verbose=2"])
        .arg(app)
        .run()?;

    let Some(notary) = notary_credentials()? else {
        eprintln!("Signed with {identity}, not notarized (no NOTARY_* credentials).");
        return Ok(());
    };

    // The service takes a zip; the ticket is then stapled to the app itself, so Gatekeeper can
    // check it offline. The release zip is made after this.
    let upload = work.join("notarize.zip");
    tool("ditto")
        .args(["-c", "-k", "--keepParent"])
        .arg(app)
        .arg(&upload)
        .run()?;
    let submitted = tool("xcrun")
        .args(["notarytool", "submit"])
        .arg(&upload)
        .args(&notary)
        .args(["--wait", "--timeout", "30m", "--output-format", "json"])
        .0
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("xcrun notarytool: {e}"))?;
    let result = work.join("notarize.json");
    std::fs::write(&result, &submitted.stdout).map_err(|e| at(&result, e))?;
    let id = plist_field(&result, "id");
    let status = plist_field(&result, "status");
    if status != "Accepted" {
        eprintln!(
            "Notarization failed (status: {}, id: {}).",
            or_none(&status),
            or_none(&id)
        );
        eprintln!("{}", String::from_utf8_lossy(&submitted.stdout));
        if !id.is_empty() {
            let _ = Command::new("xcrun")
                .args(["notarytool", "log", &id])
                .args(&notary)
                .stdout(std::io::stderr())
                .status();
        }
        return Err("the app was not notarized".into());
    }
    tool("xcrun").args(["stapler", "staple"]).arg(app).run()?;
    tool("xcrun").args(["stapler", "validate"]).arg(app).run()?;
    tool("spctl")
        .args(["--assess", "--type", "execute", "--verbose=2"])
        .arg(app)
        .run()?;
    eprintln!("Signed with {identity} and notarized ({id}).");
    Ok(())
}

fn notary_credentials() -> Result<Option<Vec<String>>> {
    if let Some(profile) = env("NOTARY_PROFILE") {
        return Ok(Some(vec!["--keychain-profile".into(), profile]));
    }
    let Some(key_id) = env("NOTARY_KEY_ID") else {
        return Ok(None);
    };
    let key = env("NOTARY_KEY_PATH").ok_or("NOTARY_KEY_PATH, the .p8 file, is not set")?;
    let issuer = env("NOTARY_ISSUER_ID").ok_or("NOTARY_ISSUER_ID is not set")?;
    Ok(Some(vec![
        "--key".into(),
        key,
        "--key-id".into(),
        key_id,
        "--issuer".into(),
        issuer,
    ]))
}

fn icon_sizes() -> Vec<(String, u32)> {
    const LOGO_PIXELS: u32 = 256;
    [16, 32, 128, 256]
        .into_iter()
        .flat_map(|size| {
            [
                (format!("icon_{size}x{size}.png"), size),
                (format!("icon_{size}x{size}@2x.png"), (size * 2).min(LOGO_PIXELS)),
            ]
        })
        .collect()
}

fn info_plist(version: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Rustyard</string>
  <key>CFBundleDisplayName</key><string>Rustyard</string>
  <key>CFBundleIdentifier</key><string>io.github.rustyardorg.rustyard</string>
  <key>CFBundleExecutable</key><string>rustyard</string>
  <key>CFBundleIconFile</key><string>Rustyard</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>MIT License</string>
</dict>
</plist>
"#
    )
}

fn plist_field(file: &Path, key: &str) -> String {
    Command::new("plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(file)
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim_end().to_string())
        .unwrap_or_default()
}

fn or_none(value: &str) -> &str {
    if value.is_empty() { "none" } else { value }
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

struct Tool(Command);

fn tool(program: &str) -> Tool {
    Tool(Command::new(program))
}

impl Tool {
    fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.0.arg(arg);
        self
    }

    fn args<I: IntoIterator<Item = S>, S: AsRef<OsStr>>(&mut self, args: I) -> &mut Self {
        self.0.args(args);
        self
    }

    fn quiet(&mut self) -> &mut Self {
        self.0.stdout(Stdio::null());
        self
    }

    fn run(&mut self) -> Result {
        let program = self.0.get_program().to_string_lossy().into_owned();
        let status = self.0.status().map_err(|e| format!("{program}: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("{:?} failed: {status}", self.0))
        }
    }
}

struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> Result<WorkDir> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("rustyard-macos-app-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&dir).map_err(|e| at(&dir, e))?;
        Ok(WorkDir(dir))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn create_dir(path: &Path) -> Result {
    std::fs::create_dir_all(path).map_err(|e| at(path, e))
}

fn at(path: &Path, error: std::io::Error) -> String {
    format!("{}: {error}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuses_the_256_pixel_logo_for_larger_slots() {
        let sizes = icon_sizes();
        assert_eq!(sizes.len(), 8);
        assert!(sizes.contains(&("icon_128x128@2x.png".to_string(), 256)));
        assert!(sizes.contains(&("icon_256x256@2x.png".to_string(), 256)));
        assert!(sizes.contains(&("icon_16x16@2x.png".to_string(), 32)));
    }

    #[test]
    fn refuses_a_missing_binary() {
        let present = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let missing = Path::new("/nonexistent/rustyard");
        let out = Path::new("/nonexistent/out");
        assert_eq!(
            run(Path::new("."), "v1.0.0", missing, &present, out),
            Err("no aarch64 binary at /nonexistent/rustyard".to_string())
        );
        assert_eq!(
            run(Path::new("."), "v1.0.0", &present, missing, out),
            Err("no x86_64 binary at /nonexistent/rustyard".to_string())
        );
    }

    #[test]
    fn puts_the_version_in_the_plist() {
        let plist = info_plist("0.16.0");
        assert!(plist.contains("<key>CFBundleShortVersionString</key><string>0.16.0</string>"));
        assert!(plist.contains("<key>CFBundleVersion</key><string>0.16.0</string>"));
    }
}
