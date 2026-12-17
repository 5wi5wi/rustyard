use super::*;
use crate::manifest::Manifest;
use crate::platform::Arch;
use crate::registry::Meta;

fn app(binaries: &[&str]) -> App {
    App {
        manifest: Manifest::parse(
            &format!(
                "name = \"Tool\"\nrepository = \"https://github.com/a/tool\"\nbinaries = [{}]",
                binaries
                    .iter()
                    .map(|b| format!("\"{b}\""))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            "tool",
        )
        .unwrap(),
        meta: Meta::default(),
    }
}

fn ex(p: &str, x: bool) -> Extracted {
    Extracted {
        path: PathBuf::from(p),
        executable: x,
    }
}

#[test]
fn finds_programs() {
    let files = [
        ex("tool-1.0/doc/README.md", false),
        ex("tool-1.0/complete/tool.bash", true),
        ex("tool-1.0/tool", true),
        ex("tool-1.0/libfoo.so", true),
    ];
    assert_eq!(
        find_executables(&app(&[]), &files, Os::Linux),
        [PathBuf::from("tool-1.0/tool")]
    );
    let win = [
        ex("t/tool.exe", false),
        ex("t/uninstall.exe", false),
        ex("t/x.dll", false),
    ];
    assert_eq!(
        find_executables(&app(&[]), &win, Os::Windows),
        [PathBuf::from("t/tool.exe")]
    );
    // Named binaries win even without an executable bit.
    let named = [ex("t/rg", false), ex("t/other", true)];
    assert_eq!(
        find_executables(&app(&["rg"]), &named, Os::Linux),
        [PathBuf::from("t/rg")]
    );
}

#[test]
fn verify_checks() {
    let h = "a".repeat(64);
    let pin = Check {
        pinned: Some(h.clone()),
        ..Check::default()
    };
    assert_eq!(verify(&pin, "f", &h).unwrap(), Verification::RegistryPin);
    assert!(verify(&pin, "f", &"b".repeat(64)).is_err());
    let dig = Check {
        digest: Some(format!("sha256:{h}")),
        ..Check::default()
    };
    assert_eq!(verify(&dig, "f", &h).unwrap(), Verification::GithubDigest);
    assert!(verify(&dig, "f", &"b".repeat(64)).is_err());
    assert_eq!(verify(&Check::default(), "f", &h).unwrap(), Verification::Unverified);
}

#[test]
fn plans_from_index_without_network() {
    let mut a = app(&[]);
    a.meta.latest_version = Some("v1.2.0".into());
    a.meta.assets = vec![
        Asset {
            name: "tool-x86_64-unknown-linux-musl.tar.gz".into(),
            url: "https://github.com/a/tool/releases/download/v1.2.0/tool-x86_64-unknown-linux-musl.tar.gz".into(),
            size: 10,
            digest: Some(format!("sha256:{}", "c".repeat(64))),
        },
        Asset {
            name: "tool-x86_64-pc-windows-msvc.zip".into(),
            url: "https://github.com/a/tool/releases/download/v1.2.0/tool-x86_64-pc-windows-msvc.zip".into(),
            size: 10,
            digest: None,
        },
    ];
    let host = Host {
        platform: Platform {
            os: Os::Linux,
            arch: Arch::X86_64,
        },
        managers: vec![],
        dpkg: false,
        rpm: false,
    };
    let p = plan(&a, &host, &Config::default(), &[]).unwrap();
    assert_eq!(p.version, "v1.2.0");
    // Pulled releases are refused, by version, by digest or as a whole app.
    let block = |versions: &[&str], sha256: &[&str]| crate::policy::Block {
        app: "tool".into(),
        versions: versions.iter().map(|v| v.to_string()).collect(),
        sha256: sha256.iter().map(|v| v.to_string()).collect(),
        reason: "Compromised.".into(),
        date: "2026-12-17".into(),
    };
    let err = plan(&a, &host, &Config::default(), &[block(&["1.2.0"], &[])]).unwrap_err();
    assert_eq!(err.0, "Tool 1.2.0 was pulled from Rustyard on 2026-12-17: Compromised.");
    assert!(plan(&a, &host, &Config::default(), &[block(&[], &[&"c".repeat(64)])]).is_err());
    assert!(plan(&a, &host, &Config::default(), &[block(&[], &[])]).is_err());
    assert!(plan(&a, &host, &Config::default(), &[block(&["1.1.0"], &[&"d".repeat(64)])]).is_ok());
    assert_eq!(p.verification, Verification::GithubDigest);
    assert!(p.is_automatic());
    let mac = Host {
        platform: Platform {
            os: Os::Macos,
            arch: Arch::Aarch64,
        },
        ..host.clone()
    };
    assert!(plan(&a, &mac, &Config::default(), &[]).is_err());
    // With Cargo available and a crate known, building from source is the fallback.
    a.meta.crate_name = Some("tool".into());
    let mac_cargo = Host {
        managers: vec![Manager::Cargo],
        ..mac
    };
    let p = plan(&a, &mac_cargo, &Config::default(), &[]).unwrap();
    assert!(matches!(
        p.action,
        Action::Package {
            manager: Manager::Cargo,
            ..
        }
    ));
}

#[test]
fn a_missing_check_stops_the_installation() {
    use Verification::*;
    assert!(keeps_promise(PublisherChecksum, Unverified, "x").is_err());
    assert!(keeps_promise(PublisherChecksum, GithubDigest, "x").is_ok());
    assert!(keeps_promise(Unverified, Unverified, "x").is_ok());
}

#[test]
fn someone_elses_program_is_never_removed_or_overwritten() {
    let dir = crate::archive::tests::temp_dir("ours");
    let paths = Paths::under(dir.clone());
    let host = Host {
        platform: Platform::current().unwrap(),
        managers: Vec::new(),
        dpkg: false,
        rpm: false,
    };
    let name = format!("tool{}", host.platform.exe_suffix());
    let app = app(&["tool"]);
    let install = |data: &str| {
        let content = dir.join("content");
        fs::create_dir_all(&content).unwrap();
        fs::write(content.join(&name), data).unwrap();
        let r = Receipt {
            id: app.id().into(),
            name: "Tool".into(),
            version: "1".into(),
            method: Method::Managed { format: Format::Zip },
            source: String::new(),
            verification: Verification::GithubDigest,
            installed_at: 0,
            files: Vec::new(),
            executables: Vec::new(),
            launch: None,
            gui: false,
            replaces: Vec::new(),
            copies: Default::default(),
            sha256: None,
        };
        let r = place(&app, &host, &paths, &content, &[ex(&name, true)], r)?;
        receipts::save(&paths, &r)?;
        Ok::<_, Error>(r)
    };
    install("one").unwrap();
    let r = install("two").unwrap();
    let link = paths.bin.join(&name);
    assert_eq!(fs::read_to_string(&link).unwrap(), "two");

    // An app that updates itself replaces its own file, where it was started.
    let own = paths.apps.join(app.id()).join(&name);
    fs::remove_file(&own).unwrap();
    fs::write(&own, "updated itself").unwrap();
    install("two").unwrap();

    // The user puts their own program there.
    fs::remove_file(&link).unwrap();
    fs::write(&link, "own").unwrap();
    assert!(install("three").unwrap_err().0.contains("was changed"));
    let out = uninstall(&r, &paths, false).unwrap();
    assert_eq!(out.kept, std::slice::from_ref(&link));
    assert_eq!(fs::read_to_string(&link).unwrap(), "own");
    assert!(!paths.apps.join(app.id()).exists());

    // Without that, everything goes, also what an update had to leave.
    fs::remove_file(&link).unwrap();
    let r = install("four").unwrap();
    let left = paths.apps.join(format!(".{}.old-123", app.id()));
    let mine = paths.apps.join(format!(".{}.old-mine", app.id()));
    fs::create_dir_all(&left).unwrap();
    fs::create_dir_all(&mine).unwrap();
    // A program that was running during an update was moved aside in bin.
    let running = paths.bin.join("tool.old-1797530285");
    fs::write(&running, "two").unwrap();
    // The user's own backups look much the same, dated or not.
    let backups = ["tool.old-1", "tool.old-20261217193000"].map(|n| paths.bin.join(n));
    for b in &backups {
        fs::write(b, "own").unwrap();
    }
    let folder = paths.bin.join("tool.old-1797530286");
    fs::create_dir_all(&folder).unwrap();
    assert!(uninstall(&r, &paths, false).unwrap().kept.is_empty());
    assert!(!link.exists() && !left.exists() && mine.exists());
    // Only Windows needs to move programs aside, so elsewhere it is not ours.
    assert_eq!(running.exists(), !cfg!(windows));
    assert!(backups.iter().all(|b| b.exists()) && folder.exists());
    fs::remove_dir_all(dir).ok();
}

#[cfg(unix)]
#[test]
fn apps_are_not_taken_from_behind_links() {
    let dir = crate::archive::tests::temp_dir("bundle");
    fs::create_dir_all(dir.join("system/Other.app")).unwrap();
    fs::create_dir_all(dir.join("image")).unwrap();
    std::os::unix::fs::symlink(dir.join("system"), dir.join("image/Applications")).unwrap();
    assert_eq!(find_app_bundle(&dir.join("image")), None);
    fs::create_dir_all(dir.join("image/Tool.app")).unwrap();
    assert_eq!(find_app_bundle(&dir.join("image")), Some(dir.join("image/Tool.app")));
    fs::remove_dir_all(dir).ok();
}

#[test]
fn libraries_are_not_installed() {
    let mut a = app(&[]);
    a.manifest.kind = Kind::Library;
    let host = Host::detect().unwrap();
    assert!(
        plan(&a, &host, &Config::default(), &[])
            .unwrap_err()
            .0
            .contains("cargo add")
    );
}

#[test]
fn updates_compare_versions() {
    let mut a = app(&[]);
    a.meta.latest_version = Some("v2.0.0".into());
    let index = Index {
        schema: 1,
        generated_at: String::new(),
        apps: vec![a],
        incumbents: vec![],
        rustyard: None,
        blocked: vec![],
    };
    let r = Receipt {
        id: "tool".into(),
        name: "Tool".into(),
        version: "v1.0.0".into(),
        method: Method::Managed { format: Format::Zip },
        source: String::new(),
        verification: Verification::Unverified,
        installed_at: 0,
        files: vec![],
        executables: vec![],
        launch: None,
        gui: false,
        replaces: vec![],
        copies: Default::default(),
        sha256: None,
    };
    assert_eq!(updates(&index, std::slice::from_ref(&r)).len(), 1);
    let current = Receipt {
        version: "2.0.0".into(),
        ..r.clone()
    };
    assert!(updates(&index, &[current]).is_empty());
    // A pulled release is not offered as an update.
    let mut pulled = index.clone();
    pulled.blocked.push(crate::policy::Block {
        app: "tool".into(),
        versions: vec!["2.0.0".into()],
        sha256: vec![],
        reason: "x".into(),
        date: "2026-12-17".into(),
    });
    assert!(updates(&pulled, std::slice::from_ref(&r)).is_empty());
}

#[test]
fn package_installs_update_through_their_manager() {
    let mut a = app(&[]);
    a.meta.latest_version = Some("v2.0.0".into());
    let host = Host {
        platform: Platform {
            os: Os::Macos,
            arch: Arch::Aarch64,
        },
        managers: vec![Manager::Homebrew],
        dpkg: false,
        rpm: false,
    };
    let r = Receipt {
        id: "tool".into(),
        name: "Tool".into(),
        version: "v1.0.0".into(),
        method: Method::Package {
            manager: Manager::Homebrew,
            package: "tool".into(),
        },
        source: "homebrew:tool".into(),
        verification: Verification::PackageManager,
        installed_at: 0,
        files: vec![],
        executables: vec![],
        launch: None,
        gui: false,
        replaces: vec![],
        copies: Default::default(),
        sha256: None,
    };
    let index = Index {
        schema: 1,
        generated_at: String::new(),
        apps: vec![a.clone()],
        incumbents: vec![],
        rustyard: None,
        blocked: vec![],
    };
    assert_eq!(updates(&index, std::slice::from_ref(&r)).len(), 1);

    let p = plan_installed(&a, Some(&r), &host, &Config::default(), &[]).unwrap();
    assert_eq!(
        p.action,
        Action::Package {
            manager: Manager::Homebrew,
            package: "tool".into(),
            upgrade: true,
        }
    );
    assert_eq!(p.version, "v2.0.0");
    assert!(
        p.summary().starts_with("Update `tool` with Homebrew"),
        "{}",
        p.summary()
    );
    assert!(!unattended(&p), "a package manager never runs unasked");

    // The manager installed an older version than the release.
    let old = Receipt {
        version: "1.5.0".into(),
        ..r.clone()
    };
    let said = behind(&old, "v2.0.0").unwrap();
    assert!(said.starts_with("Homebrew does not have 2.0.0 yet"), "{said}");
    assert!(
        behind(
            &Receipt {
                version: "2.0.0".into(),
                ..r.clone()
            },
            "v2.0.0"
        )
        .is_none()
    );
    assert!(updates(&index, std::slice::from_ref(&old)).len() == 1, "still offered");

    // Without the manager it does not fall back to a second copy.
    let gone = Host {
        managers: vec![],
        ..host
    };
    let err = plan_installed(&a, Some(&r), &gone, &Config::default(), &[]).unwrap_err();
    assert!(err.0.contains("no longer finds"), "{err}");

    // A pulled application is not updated through its package manager either.
    let pulled = crate::policy::Block {
        app: "tool".into(),
        versions: vec![],
        sha256: vec![],
        reason: "Compromised.".into(),
        date: "2026-12-17".into(),
    };
    let err = plan_installed(&a, Some(&r), &host, &Config::default(), &[pulled]).unwrap_err();
    assert!(err.0.contains("was pulled from Rustyard"), "{err}");
}
