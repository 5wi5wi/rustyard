//! Downloads a file of the `registry` release, for workflows that must not
//! go on without the one published last.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const PAUSES: [u64; 4] = [10, 30, 60, 0];

pub(crate) fn published_file(name: &str, out: &Path) -> Result<(), String> {
    let compressed = PathBuf::from(format!("{}.gz", out.display()));
    let pauses = if std::env::var_os("RUSTYARD_RETRY_AT_ONCE").is_some() {
        [0; 4]
    } else {
        PAUSES
    };
    for pause in pauses {
        if download(name, out)
            || (name == "index.json" && download("index.json.gz", &compressed) && unpack(&compressed, out))
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(pause));
    }
    let _ = std::fs::remove_file(out);
    let _ = std::fs::remove_file(&compressed);
    println!(
        "::error::{name} could not be downloaded from the registry release. Run this again, or with first_run if it was never published."
    );
    Err(format!("{name} was not downloaded"))
}

fn download(name: &str, out: &Path) -> bool {
    let done = Command::new("gh")
        .args(["release", "download", "registry", "-p", name, "-O"])
        .arg(out)
        .arg("--clobber")
        .status();
    done.is_ok_and(|s| s.success()) && std::fs::metadata(out).is_ok_and(|m| m.len() > 0)
}

fn unpack(compressed: &Path, out: &Path) -> bool {
    let mut bytes = Vec::new();
    let read =
        std::fs::File::open(compressed).and_then(|f| flate2::read::MultiGzDecoder::new(f).read_to_end(&mut bytes));
    read.and_then(|_| std::fs::write(out, &bytes))
        .and_then(|()| std::fs::remove_file(compressed))
        .is_ok()
}
