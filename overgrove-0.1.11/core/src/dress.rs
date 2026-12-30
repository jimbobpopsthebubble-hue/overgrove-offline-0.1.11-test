//! Shows the player's skin in the game without an account: a resource pack that redraws the
//! default skins. It is made from the player's own picture, and only they see it.

use serde_json::{Value, json};
use std::{fs, io::Read, path::Path};

/// The skin as PNGs, one for each shape the game's default skins come in.
#[derive(Clone)]
pub struct Dress {
    pub wide: Vec<u8>,
    pub slim: Vec<u8>,
    /// 64x32, for Minecraft before 1.8.
    pub old: Vec<u8>,
}
const NAME: &str = "Overgrove skin";

/// The pack's version number, and the number the options file carries.
fn formats(info: Option<&Value>, version: &str) -> (u64, Option<u64>) {
    let pack = info.map(|v| &v["pack_version"]);
    let n = pack.and_then(|p| p.as_u64().or(p["resource"].as_u64()).or(p["resource_major"].as_u64()));
    let guess = || {
        let minor: u32 = version.split('.').nth(1).and_then(|m| m.parse().ok()).unwrap_or(0);
        match minor { 0..=8 => 1, 9 | 10 => 2, 11 | 12 => 3, _ => 4 }
    };
    (n.unwrap_or_else(guess), info.and_then(|v| v["world_version"].as_u64()))
}

/// `resourcePacks:[...]` with our pack in it, whatever else is chosen.
fn with_pack(options: &str, entry: &str, first: Option<&str>) -> Option<String> {
    let mut found = false;
    let mut lines: Vec<String> = options.lines().map(String::from).collect();
    for l in lines.iter_mut() {
        let Some(list) = l.strip_prefix("resourcePacks:") else { continue };
        found = true;
        // Not a list we understand: leave the player's file alone.
        let mut list: Vec<String> = serde_json::from_str(list).ok()?;
        if list.iter().any(|p| p == entry) {
            return None;
        }
        list.push(entry.into());
        *l = format!("resourcePacks:{}", serde_json::to_string(&list).ok()?);
    }
    if !found {
        let list: Vec<&str> = first.into_iter().chain([entry]).collect();
        lines.push(format!("resourcePacks:{}", serde_json::to_string(&list).ok()?));
    }
    Some(lines.join("\n") + "\n")
}

/// Never stops a launch: without the pack the game simply shows a default skin.
pub(crate) fn put_on(jar: &Path, version: &str, game: &Path, dress: Option<&Dress>) -> Option<()> {
    let pack = game.join("resourcepacks").join(NAME);
    let Some(d) = dress else {
        // Only what is in it by our hand.
        if pack.join("overgrove").exists() {
            let _ = fs::remove_dir_all(&pack);
        }
        return None;
    };
    let mut zip = zip::ZipArchive::new(fs::File::open(jar).ok()?).ok()?;
    let mut read = |name: &str| -> Option<Vec<u8>> {
        let mut b = Vec::new();
        zip.by_name(name).ok()?.read_to_end(&mut b).ok()?;
        Some(b)
    };
    let info = read("version.json").and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    const DIR: &str = "assets/minecraft/textures/entity/";
    let old = read(&format!("{DIR}steve.png")).is_some_and(|b| b.get(20..24) == Some(&[0, 0, 0, 32]));
    let mut skins: Vec<(String, &Vec<u8>)> = Vec::new();
    for n in zip.file_names().filter_map(|n| n.ok()) {
        let Some(short) = n.strip_prefix(DIR) else { continue };
        let picture = match short {
            "steve.png" if old => &d.old,
            "steve.png" => &d.wide,
            "alex.png" => &d.slim,
            s if s.starts_with("player/wide/") && s.ends_with(".png") => &d.wide,
            s if s.starts_with("player/slim/") && s.ends_with(".png") => &d.slim,
            _ => continue,
        };
        if !short.contains("..") {
            skins.push((n.to_string(), picture));
        }
    }
    if skins.is_empty() {
        return None;
    }
    let (format, world) = formats(info.as_ref(), version);
    fs::create_dir_all(&pack).ok()?;
    fs::write(pack.join("overgrove"), "Made by Overgrove. It is written again at each start.").ok()?;
    let mut about = json!({ "pack_format": format, "description": "Your skin, seen only by you" });
    if format >= 65 {
        (about["min_format"], about["max_format"]) = (format.into(), format.into());
    }
    fs::write(pack.join("pack.mcmeta"), json!({ "pack": about }).to_string()).ok()?;
    for (name, picture) in skins {
        let to = pack.join(name);
        fs::create_dir_all(to.parent()?).ok()?;
        fs::write(to, picture).ok()?;
    }
    let options = game.join("options.txt");
    let now = match fs::read_to_string(&options) {
        Ok(s) => s,
        Err(_) if options.exists() => return None,
        Err(_) => world.map_or(String::new(), |w| format!("version:{w}\n")),
    };
    let new = if format >= 4 { with_pack(&now, &format!("file/{NAME}"), Some("vanilla")) } else { with_pack(&now, NAME, None) };
    if let Some(new) = new {
        let part = options.with_extension("overgrove");
        fs::write(&part, new).and_then(|_| fs::rename(&part, &options)).ok()?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_players_choices_stay() {
        let was = "fov:0.5\nresourcePacks:[\"vanilla\",\"file/Faithful.zip\"]\nlang:de_de\n";
        let now = with_pack(was, "file/Overgrove skin", Some("vanilla")).unwrap();
        assert_eq!(now, "fov:0.5\nresourcePacks:[\"vanilla\",\"file/Faithful.zip\",\"file/Overgrove skin\"]\nlang:de_de\n");
        assert_eq!(with_pack(&now, "file/Overgrove skin", Some("vanilla")), None);
        assert_eq!(with_pack("resourcePacks:oops", "x", None), None);
        assert_eq!(with_pack("", "x", None).unwrap(), "resourcePacks:[\"x\"]\n");
    }
    #[test]
    fn pack_numbers_of_every_era() {
        assert_eq!(formats(Some(&json!({"pack_version": 7})), "1.17.1").0, 7);
        assert_eq!(formats(Some(&json!({"pack_version": {"resource": 34, "data": 48}, "world_version": 3955})), "1.21.1"), (34, Some(3955)));
        assert_eq!(formats(Some(&json!({"pack_version": {"resource_major": 88, "resource_minor": 1}})), "26.4").0, 88);
        assert_eq!(formats(None, "1.12.2").0, 3);
    }
}
