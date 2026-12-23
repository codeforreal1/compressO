// The existing update service uses base64-wrapped Minisign keys and signatures.
use base64::{engine::general_purpose::STANDARD, Engine};
use minisign::{PublicKey, PublicKeyBox, SecretKey, SecretKeyBox};
use std::{env, error::Error, fs, path::PathBuf};

#[path = "../../../../src/sys/updater_signature.rs"]
mod updater_signature;

fn sign(
    data: &[u8],
    key: &str,
    password: String,
    public_key: &str,
) -> Result<String, Box<dyn Error>> {
    let secret = String::from_utf8(STANDARD.decode(key.trim())?)?;
    let secret = SecretKey::from_box(SecretKeyBox::from_string(&secret)?, Some(password))?;
    let public = String::from_utf8(STANDARD.decode(public_key.trim())?)?;
    let public = PublicKey::from_box(PublicKeyBox::from_string(&public)?)?;
    let signature = minisign::sign(Some(&public), &secret, data, None, None)?;
    Ok(STANDARD.encode(signature.to_string()))
}

fn main() -> Result<(), Box<dyn Error>> {
    let file = PathBuf::from(env::args_os().nth(1).ok_or("Expected updater file")?);
    let data = fs::read(&file)?;
    let signature = sign(
        &data,
        &env::var("TAURI_SIGNING_PRIVATE_KEY")?,
        env::var("TAURI_SIGNING_PRIVATE_KEY_PASSWORD").unwrap_or_default(),
        updater_signature::UPDATER_PUBKEY_B64,
    )?;
    updater_signature::verify_minisign(&data, &signature)?;
    let mut destination = file.into_os_string();
    destination.push(".sig");
    fs::write(destination, signature)?;
    Ok(())
}

#[test]
fn compatible_with_desktop_verifier() {
    let keys = minisign::KeyPair::generate_encrypted_keypair(Some("test".into())).unwrap();
    let secret = STANDARD.encode(keys.sk.to_box(None).unwrap().to_string());
    let public = keys.pk.to_box().unwrap().to_string();
    let data = b"installer";
    let encoded = sign(data, &secret, "test".into(), &STANDARD.encode(&public)).unwrap();
    let text = String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap();
    let signature = minisign_verify::Signature::decode(&text).unwrap();
    let key = minisign_verify::PublicKey::decode(&public).unwrap();
    key.verify(data, &signature, false).unwrap();
    assert!(key.verify(b"changed", &signature, false).is_err());
}
