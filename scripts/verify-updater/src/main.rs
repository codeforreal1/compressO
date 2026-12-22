// Compile only the app's verifier so the release job needs no desktop dependencies.
#[path = "../../../gpui-app/src/sys/updater_signature.rs"]
mod updater_signature;

fn main() -> Result<(), String> {
    let path = std::env::args_os().nth(1).ok_or("Expected updater file")?;
    let data = std::fs::read(path).map_err(|err| err.to_string())?;
    let signature = std::io::read_to_string(std::io::stdin()).map_err(|err| err.to_string())?;
    updater_signature::verify_minisign(&data, &signature)
}
