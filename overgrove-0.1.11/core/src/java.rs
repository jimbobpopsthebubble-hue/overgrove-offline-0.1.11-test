//! Java runtime detection and Adoptium JDK installation.
use crate::net::{self, CANCELLED, Job};
use std::{
    collections::HashSet,
    fs,
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};
use zip::ZipArchive;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JavaRuntime {
    pub path: PathBuf,
    pub version: String,
    pub vendor: String,
    pub label: String,
}

fn read_release(home: &Path) -> (String, String) {
    let Ok(text) = fs::read_to_string(home.join("release")) else {
        return (String::new(), String::new());
    };
    let mut ver = String::new();
    let mut vendor = String::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let val = v.trim().trim_matches('"');
        match k.trim() {
            "JAVA_VERSION" => ver = val.to_string(),
            "IMPLEMENTOR" => vendor = val.to_string(),
            _ => {}
        }
    }
    (ver, vendor)
}

fn push_java(dir: &Path, seen: &mut HashSet<String>, out: &mut Vec<JavaRuntime>) {
    let exe = ["bin\\javaw.exe", "bin\\java.exe", "javaw.exe", "java.exe"]
        .into_iter()
        .map(|rel| dir.join(rel))
        .find(|p| p.is_file());
    let Some(exe) = exe else { return };
    let key = exe.to_string_lossy().to_ascii_lowercase();
    if !seen.insert(key) {
        return;
    }
    let home = exe.parent().and_then(|p| if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) { p.parent() } else { Some(p) }).unwrap_or(dir);
    let (version, vendor) = read_release(home);
    let name = home.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let label = match (version.is_empty(), vendor.is_empty()) {
        (false, false) => format!("Java {version} ({vendor})"),
        (false, true) => format!("Java {version}"),
        (true, _) if !name.is_empty() => format!("Java ({name})"),
        _ => exe.to_string_lossy().into_owned(),
    };
    out.push(JavaRuntime { path: exe, version, vendor, label });
}

fn scan_dir(dir: &Path, depth: u8, seen: &mut HashSet<String>, out: &mut Vec<JavaRuntime>) {
    if !dir.is_dir() {
        return;
    }
    push_java(dir, seen, out);
    if depth == 0 {
        return;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                scan_dir(&e.path(), depth - 1, seen, out);
            }
        }
    }
}

fn ver_key(v: &str) -> (u32, u32, u32) {
    let mut parts = v.split(['.', '_', '+']).filter_map(|p| p.parse::<u32>().ok());
    let a = parts.next().unwrap_or(0);
    let b = parts.next().unwrap_or(0);
    let c = parts.next().unwrap_or(0);
    if a == 1 { (b, c, 0) } else { (a, b, c) }
}

/// Scans Overgrove's runtimes folder, standard Windows JDK locations, `JAVA_HOME`, and `PATH`.
pub fn detect_javas(root: &Path) -> Vec<JavaRuntime> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    scan_dir(&root.join("runtimes"), 3, &mut seen, &mut out);
    for base in [
        r"C:\Program Files\Eclipse Adoptium",
        r"C:\Program Files\Java",
        r"C:\Program Files\Microsoft",
        r"C:\Program Files\Zulu",
        r"C:\Program Files\BellSoft",
        r"C:\Program Files\Amazon Corretto",
    ] {
        scan_dir(Path::new(base), 2, &mut seen, &mut out);
    }
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        scan_dir(Path::new(&home), 0, &mut seen, &mut out);
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            push_java(&dir, &mut seen, &mut out);
        }
    }
    out.sort_by(|a, b| ver_key(&b.version).cmp(&ver_key(&a.version)).then_with(|| a.label.cmp(&b.label)));
    out
}

/// Downloads and extracts an Eclipse Adoptium JDK (8, 17, or 21) into `root/runtimes/adoptium-<major>`.
pub fn install_adoptium(root: &Path, major: u32, progress: &dyn Fn(&str, f32) -> bool) -> Result<PathBuf, String> {
    let runtimes = root.join("runtimes");
    fs::create_dir_all(&runtimes).map_err(|e| format!("Couldn't create runtimes folder: {e}"))?;
    let zip_path = runtimes.join(format!("adoptium-{major}.zip"));
    let list: serde_json::Value = serde_json::from_str(&net::text(&format!("https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture=x64&image_type=jdk&os=windows&vendor=eclipse"))?).unwrap_or_default();
    let package = &list[0]["binary"]["package"];
    let (Some(url), Some(sha256)) = (package["link"].as_str().filter(|u| u.starts_with("https://github.com/adoptium/")), package["checksum"].as_str()) else {
        return Err(format!("Adoptium has no Java {major} with a checksum right now. Try again later."));
    };
    let url = url.to_string();
    let cancel = AtomicBool::new(false);
    if !progress(&format!("Downloading Java {major} from Adoptium"), 0.05) {
        return Err(CANCELLED.into());
    }
    let job = Job { url, path: zip_path.clone(), sha1: None, size: 0 };
    net::download(&job, &cancel, &|_| {
        if !progress(&format!("Downloading Java {major}"), 0.45) {
            cancel.store(true, Relaxed);
        }
    })?;
    if cancel.load(Relaxed) {
        let _ = fs::remove_file(&zip_path);
        return Err(CANCELLED.into());
    }
    if !net::sha256_of(&zip_path).is_some_and(|h| h.eq_ignore_ascii_case(sha256)) {
        let _ = fs::remove_file(&zip_path);
        return Err("Java didn't match its checksum, so it was thrown away. Try again later.".into());
    }
    let dest = runtimes.join(format!("adoptium-{major}"));
    let _ = fs::remove_dir_all(&dest);
    let extract = (|| -> Result<PathBuf, String> {
        let f = fs::File::open(&zip_path).map_err(|e| format!("Couldn't open downloaded JDK zip: {e}"))?;
        let mut z = ZipArchive::new(io::BufReader::new(f)).map_err(|e| format!("Downloaded JDK archive is invalid: {e}"))?;
        let total = z.len().max(1);
        let mut javaw = None;
        for idx in 0..z.len() {
            if idx % 20 == 0 && !progress(&format!("Extracting Java {major}"), 0.5 + 0.5 * (idx as f32 / total as f32)) {
                return Err(CANCELLED.into());
            }
            let mut entry = z.by_index(idx).map_err(|e| format!("Failed reading JDK archive: {e}"))?;
            let Some(rel) = entry.enclosed_name() else { continue };
            let mut comps = rel.components();
            let _ = comps.next(); // strip top-level jdk-... folder
            let trimmed: PathBuf = comps.collect();
            if trimmed.as_os_str().is_empty() {
                continue;
            }
            let out_path = dest.join(&trimmed);
            if entry.is_dir() {
                fs::create_dir_all(&out_path).map_err(|e| format!("Failed creating {}: {e}", out_path.display()))?;
                continue;
            }
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
            }
            let mut out = fs::File::create(&out_path).map_err(|e| format!("Failed writing {}: {e}", out_path.display()))?;
            io::copy(&mut entry, &mut out).map_err(|e| format!("Failed extracting {}: {e}", out_path.display()))?;
            if trimmed.ends_with(Path::new("bin").join("javaw.exe")) {
                javaw = Some(out_path);
            }
        }
        javaw.ok_or_else(|| "Extracted JDK did not contain bin\\javaw.exe.".into())
    })();
    let _ = fs::remove_file(&zip_path);
    if extract.is_err() {
        let _ = fs::remove_dir_all(&dest);
    }
    extract
}
