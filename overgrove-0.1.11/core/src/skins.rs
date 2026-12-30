//! Skins and capes of Microsoft accounts.

use crate::{
    account::{self, SERVICES},
    net,
};
use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Cape {
    pub id: String,
    pub name: String,
    pub url: String,
    pub active: bool,
}

fn send(method: &str, root: &Path, id: &str, path: &str, body: Option<(&str, &[u8])>) -> Result<Value, String> {
    let token = account::token(root, id)?;
    match net::api(method, &format!("{SERVICES}/minecraft/profile{path}"), Some(&token), body)? {
        (200..=299, answer) => Ok(answer),
        (429, _) => Err("Mojang asks to slow down. Try again in a minute.".into()),
        (401, _) => Err("Your sign-in has expired. Sign in again.".into()),
        (code, _) => Err(format!("Mojang refused the change (error {code}).")),
    }
}

/// A skin is a 64x64 (or old 64x32) PNG.
fn check_skin(png: &[u8]) -> Result<(), String> {
    let size = |at: usize| png.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
    let ok = png.starts_with(b"\x89PNG\r\n\x1a\n") && size(16) == Some(64) && matches!(size(20), Some(32 | 64)) && png.len() < 1 << 20;
    if ok { Ok(()) } else { Err("A skin has to be a PNG picture of 64x64 (or 64x32) pixels.".into()) }
}

pub fn set_skin(root: &Path, id: &str, png: &[u8], slim: bool) -> Result<(), String> {
    check_skin(png)?;
    let edge = "----overgrove-skin-7f3a9c";
    let model = if slim { "slim" } else { "classic" };
    let mut body = format!(
        "--{edge}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{model}\r\n--{edge}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(png);
    body.extend_from_slice(format!("\r\n--{edge}--\r\n").as_bytes());
    send("POST", root, id, "/skins", Some((&format!("multipart/form-data; boundary={edge}"), &body)))?;
    Ok(())
}

pub fn capes(root: &Path, id: &str) -> Result<Vec<Cape>, String> {
    let profile = send("GET", root, id, "", None)?;
    let text = |c: &Value, k: &str| c[k].as_str().unwrap_or("").to_string();
    Ok(profile["capes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| Cape { id: text(c, "id"), name: text(c, "alias"), url: text(c, "url"), active: c["state"] == "ACTIVE" })
        .collect())
}

pub fn set_cape(root: &Path, id: &str, cape: Option<&str>) -> Result<(), String> {
    match cape {
        Some(cape) => {
            let body = json!({ "capeId": cape }).to_string();
            send("PUT", root, id, "/capes/active", Some(("application/json", body.as_bytes())))?
        }
        None => send("DELETE", root, id, "/capes/active", None)?,
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_skin_sized_pictures() {
        let png = |w: u32, h: u32| [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &w.to_be_bytes(), &h.to_be_bytes()].concat();
        assert!(check_skin(&png(64, 64)).is_ok() && check_skin(&png(64, 32)).is_ok());
        assert!(check_skin(&png(128, 128)).is_err() && check_skin(b"nope").is_err());
    }
}
