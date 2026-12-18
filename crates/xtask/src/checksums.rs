use std::path::Path;

use sha2::{Digest, Sha256};

pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn write_sha256_file(file: &Path) -> Result<(), String> {
    let name = file
        .file_name()
        .ok_or_else(|| format!("{} names no file", file.display()))?;
    let name = name.to_string_lossy();
    let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let line = format!("{}  {name}\n", sha256(&bytes));
    let sum_file = file.with_file_name(format!("{name}.sha256"));
    std::fs::write(&sum_file, line).map_err(|e| format!("{}: {e}", sum_file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_like_sha256sum() {
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
