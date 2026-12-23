//! Downloads and unpacks what a submitted app installs.

use crate::File;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_BYTES: &str = "1000000000";

#[derive(Debug, PartialEq, Eq)]
pub enum Failed {
    Download,
    Checksum,
}

pub fn fetch(file: &File, to: &Path) -> Result<(), Failed> {
    let got = Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "--max-filesize", MAX_BYTES, "-o"])
        .arg(to)
        .arg(&file.url)
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !got {
        return Err(Failed::Download);
    }
    match file.sha256.as_deref().filter(|s| !s.is_empty()) {
        Some(wanted) if !sha256(to).is_ok_and(|found| found.eq_ignore_ascii_case(wanted)) => Err(Failed::Checksum),
        _ => Ok(()),
    }
}

fn sha256(path: &Path) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut file = io::BufReader::with_capacity(1 << 20, fs::File::open(path)?);
    loop {
        let read = file.fill_buf()?;
        if read.is_empty() {
            break;
        }
        hash.update(read);
        let used = read.len();
        file.consume(used);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// What the unpacked files are for. An AppImage is opened to read the programs
/// in it, but runs as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Read,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Tar,
    Zip,
    Deb,
    Rpm,
    Gzip,
    Xz,
    SevenZip,
    Program,
}

fn format(name: &str, purpose: Purpose) -> Format {
    let ends = |endings: &[&str]| endings.iter().any(|e| name.ends_with(e));
    if ends(&[
        ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.bz2", ".tbz2", ".tar.zst", ".tar",
    ]) {
        Format::Tar
    } else if ends(&[".zip"]) {
        Format::Zip
    } else if ends(&[".deb"]) {
        Format::Deb
    } else if ends(&[".rpm"]) {
        Format::Rpm
    } else if ends(&[".gz"]) {
        Format::Gzip
    } else if ends(&[".xz"]) {
        Format::Xz
    } else if purpose == Purpose::Read
        && (ends(&[".dmg", ".msi", ".AppImage", ".appimage"])
            || (ends(&[".exe"]) && (name.contains("setup") || name.contains("installer"))))
    {
        Format::SevenZip
    } else {
        Format::Program
    }
}

pub fn unpack(name: &str, file: &Path, to: &Path, purpose: Purpose) -> io::Result<()> {
    let program = to.join("program");
    match format(name, purpose) {
        Format::Tar => run(Command::new("tar")
            .arg("-xf")
            .arg(file)
            .arg("-C")
            .arg(to)
            .arg("--no-same-owner")),
        Format::Zip => run(Command::new("unzip").arg("-q").arg(file).arg("-d").arg(to)),
        Format::Deb => run(Command::new("dpkg-deb").arg("-x").arg(file).arg(to)),
        Format::Rpm => unpack_rpm(file, to),
        Format::Gzip => run(Command::new("gunzip")
            .arg("-c")
            .arg(file)
            .stdout(fs::File::create(program)?)),
        Format::Xz => run(Command::new("xz")
            .arg("-dc")
            .arg(file)
            .stdout(fs::File::create(program)?)),
        Format::SevenZip => {
            let mut out = std::ffi::OsString::from("-o");
            out.push(to);
            run(Command::new("7z")
                .args(["x", "-y", "-bd"])
                .arg(out)
                .arg(file)
                .stdout(Stdio::null()))
        }
        Format::Program => fs::copy(file, program).map(drop),
    }
}

fn unpack_rpm(file: &Path, to: &Path) -> io::Result<()> {
    let mut reader = Command::new("rpm2cpio")
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let archive = reader.stdout.take().map_or_else(Stdio::null, Stdio::from);
    let unpacked = Command::new("cpio")
        .args(["-idm", "--quiet", "--no-absolute-filenames"])
        .current_dir(to)
        .stdin(archive)
        .stderr(Stdio::null())
        .status();
    succeeded(reader.wait()?)?;
    succeeded(unpacked?)
}

fn run(command: &mut Command) -> io::Result<()> {
    succeeded(command.stdin(Stdio::null()).stderr(Stdio::null()).status()?)
}

fn succeeded(status: std::process::ExitStatus) -> io::Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(status.to_string()))
    }
}

/// Every regular file under `dir`, without following links.
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(entry.path()),
                Ok(kind) if kind.is_file() => found.push(entry.path()),
                _ => {}
            }
        }
    }
    found
}

pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Result<Folder, String> {
        let dir = std::env::temp_dir().join(format!("rustyard-{name}-{}", std::process::id()));
        fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Folder(dir))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_unpacked_by_its_name() {
        for (name, wanted) in [
            ("a.tar.gz", Format::Tar),
            ("a.tar.zst", Format::Tar),
            ("a.gz", Format::Gzip),
            ("a.tar.xz", Format::Tar),
            ("a.xz", Format::Xz),
            ("a.AppImage", Format::SevenZip),
            ("a-setup-x64.exe", Format::SevenZip),
            ("a-installer.exe", Format::SevenZip),
            ("a.exe", Format::Program),
            ("setup", Format::Program),
        ] {
            assert_eq!(format(name, Purpose::Read), wanted, "{name}");
        }
        assert_eq!(format("a.AppImage", Purpose::Run), Format::Program);
    }

    #[test]
    fn a_checksum_is_of_the_whole_file() {
        let folder = Folder::new("sha256-test").unwrap();
        let file = folder.0.join("a");
        fs::write(&file, "abc").unwrap();
        assert_eq!(
            sha256(&file).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
