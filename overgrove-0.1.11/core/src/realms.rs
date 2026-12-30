//! The Realms an account owns or was invited to, asked for the way Minecraft itself does.
use crate::{account, net};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Realm {
    pub id: u64,
    pub name: String,
    pub owner: String,
    pub open: bool,
    pub expired: bool,
    /// The Minecraft it runs, when the owner has started it once.
    pub version: String,
}

fn read(answer: &serde_json::Value) -> Vec<Realm> {
    let word = |v: &serde_json::Value| v.as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(80).collect::<String>();
    answer["servers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some(Realm { id: s["id"].as_u64()?, name: word(&s["name"]), owner: word(&s["owner"]), open: s["state"] == "OPEN", expired: s["expired"] == true, version: word(&s["activeVersion"]) }))
        .collect()
}

pub fn realms(root: &Path, account: &str, mc: &str) -> Result<Vec<Realm>, String> {
    if !mc.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
        return Ok(vec![]);
    }
    let cookie = account::realms_cookie(root, account, mc)?;
    match net::api_as("GET", "https://pc.realms.minecraft.net/worlds", Some(("Cookie", &cookie)), None)? {
        (200, answer) => Ok(read(&answer)),
        (code, _) => Err(format!("Realms answered with an error ({code}). Try again later.")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_list() {
        let v = serde_json::json!({"servers": [
            {"id": 7, "owner": "alex", "name": "Our Realm", "state": "OPEN", "expired": false, "activeVersion": "1.21.8"},
            {"id": 8, "owner": null, "name": "Old", "state": "CLOSED", "expired": true}, {"name": "no id"}]});
        let r = super::read(&v);
        assert_eq!(r.len(), 2);
        assert!(r[0].open && r[0].version == "1.21.8" && r[0].owner == "alex");
        assert!(!r[1].open && r[1].expired && r[1].version.is_empty());
        assert!(super::read(&serde_json::Value::Null).is_empty());
    }
}
