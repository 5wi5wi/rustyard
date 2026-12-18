//! Compresses the registry snapshot compiled into the binary: 737 KB of
//! JSON becomes about 170 KB. `registry::bundled` inflates it when used.

use std::io::Write;
use std::path::PathBuf;

fn main() {
    let src = "../../registry/index.json";
    println!("cargo::rerun-if-changed={src}");
    let json = std::fs::read_to_string(src).expect("registry/index.json");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    z.write_all(json.as_bytes()).unwrap();
    std::fs::write(out.join("index.json.deflate"), z.finish().unwrap()).unwrap();
    // The timestamp separately, so choosing between the snapshot and a
    // cached download needs no inflating. A test checks it against the JSON.
    let key = "\"generated_at\":";
    let at = json.find(key).expect("generated_at in registry/index.json") + key.len();
    let value = json[at..]
        .trim_start()
        .strip_prefix('"')
        .expect("generated_at is a string");
    let value = &value[..value.find('"').expect("generated_at ends")];
    std::fs::write(out.join("generated_at"), value).unwrap();
}
