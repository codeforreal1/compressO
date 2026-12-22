//! Shared by the desktop updater and the release CI verifier.

use base64::Engine as _;
use minisign_verify::{PublicKey, Signature};

/// Pinned minisign public key matching `src-tauri/tauri.conf.json` (`6CF23E01C75678F8`).
pub const UPDATER_PUBKEY_B64: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDZDRjIzRTAxQzc1Njc4RjgKUldUNGVGYkhBVDd5YkJNejh2aHlOeS9XekFOcUlxUXhIYlBLS1ZLdHJzVW4zRVE1QUhUUjZOd0QK";

fn decode_pubkey() -> Result<PublicKey, String> {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(UPDATER_PUBKEY_B64.trim())
        .map_err(|e| format!("Invalid updater public key encoding: {e}"))?;
    let text = String::from_utf8(raw)
        .map_err(|e| format!("Invalid updater public key UTF-8: {e}"))?;
    PublicKey::decode(&text).map_err(|e| format!("Invalid updater public key: {e}"))
}

pub fn verify_minisign(data: &[u8], signature_str: &str) -> Result<(), String> {
    let pk = decode_pubkey()?;
    let trimmed = signature_str.trim();
    let decoded_text = match base64::engine::general_purpose::STANDARD.decode(trimmed) {
        Ok(bytes) => String::from_utf8(bytes)
            .map_err(|e| format!("Invalid updater signature UTF-8: {e}"))?,
        Err(_) => trimmed.to_string(),
    };
    let sig = Signature::decode(&decoded_text)
        .map_err(|e| format!("Invalid updater signature format: {e}"))?;
    pk.verify(data, &sig, false)
        .map_err(|e| format!("Update signature verification failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_pubkey_decodes_cleanly() {
        let raw = base64::engine::general_purpose::STANDARD
            .decode(UPDATER_PUBKEY_B64.trim())
            .expect("base64 pubkey");
        let text = String::from_utf8(raw).expect("utf8 pubkey");
        assert!(text.contains("6CF23E01C75678F8"));
        decode_pubkey().expect("pinned pubkey must decode");
    }

    #[test]
    fn verify_minisign_rejects_invalid_signature() {
        let err = verify_minisign(b"hello", "not-a-valid-signature").unwrap_err();
        assert!(err.contains("Invalid updater signature"));
    }
}
