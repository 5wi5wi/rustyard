//! What is stored in place of a device ID and an address. Without the key
//! nobody can tell which device or address a hash belongs to.

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

/// 32 random bytes are 44 characters in base64 and 64 in hex.
const MIN_KEY: usize = 32;

pub struct Key(String);

impl Key {
    pub fn new(secret: String) -> Option<Self> {
        (secret.len() >= MIN_KEY).then_some(Self(secret))
    }

    /// Different for each request, so two votes cannot be tied to one device.
    pub fn device(&self, request: u32, id: &str) -> String {
        self.hash(&["device", &request.to_string(), id])
    }

    /// Different for each day, so two days cannot be tied to one network.
    pub fn network(&self, day: &str, network: &str) -> String {
        self.hash(&["network", day, network])
    }

    fn hash(&self, parts: &[&str]) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.0.as_bytes()).expect("HMAC takes a key of any length");
        mac.update(parts.join("|").as_bytes());
        mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: &str = "3f2b8c1e-9d47-4a6b-8e15-0c7d2f9a4b63";

    fn key(fill: &str) -> Key {
        Key::new(fill.repeat(MIN_KEY)).unwrap()
    }

    #[test]
    fn a_device_differs_between_requests_and_a_network_between_days() {
        let k = key("k");
        assert_eq!(k.device(1, DEVICE), k.device(1, DEVICE));
        assert_ne!(k.device(1, DEVICE), k.device(2, DEVICE));
        assert_ne!(k.device(1, DEVICE), key("x").device(1, DEVICE));
        let ip = "203.0.113.9";
        assert_ne!(k.network("2026-12-22", ip), k.network("2026-12-23", ip));
        assert_eq!(k.device(1, DEVICE).len(), 64);
    }

    #[test]
    fn a_short_key_is_no_key() {
        assert!(Key::new(String::new()).is_none());
        assert!(Key::new("k".repeat(MIN_KEY - 1)).is_none());
    }
}
