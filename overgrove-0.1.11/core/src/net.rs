//! Streaming downloads: to a .part file, checked, then renamed.

use sha1::{Digest, Sha1};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    thread,
    time::Duration,
};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const THREADS: usize = 12;
const TRIES: u32 = 4;
pub(crate) const CANCELLED: &str = "Cancelled";

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .user_agent("Overgrove/0.1")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        // A stalled download is retried instead of hanging.
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(3600)))
        .max_idle_connections(THREADS * 2)
        .max_idle_connections_per_host(THREADS)
        .build()
        .into()
});

#[derive(Clone, Debug)]
pub(crate) struct Job {
    pub url: String,
    pub path: PathBuf,
    pub sha1: Option<String>,
    /// 0 = unknown.
    pub size: u64,
}

impl Job {
    /// Files already there are only size-checked, so a second launch is fast.
    pub fn present(&self) -> bool {
        fs::metadata(&self.path).is_ok_and(|m| m.is_file() && (self.size == 0 || m.len() == self.size))
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn matches_sha1(path: &Path, sha1: &str) -> bool {
    sha1_of(path).is_some_and(|found| found.eq_ignore_ascii_case(sha1))
}

pub(crate) fn sha1_of(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut hash = Sha1::new();
    let mut buf = [0; 16 * 1024];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hash.update(&buf[..n]),
            Err(_) => return None,
        }
    }
    Some(hex(&hash.finalize()))
}

/// Read in pieces: a game download is too big to hold in memory.
pub(crate) fn sha256_of(path: &Path) -> Option<String> {
    use windows::Win32::Security::Cryptography::*;
    let mut f = fs::File::open(path).ok()?;
    let (mut hash, mut out) = (BCRYPT_HASH_HANDLE::default(), [0u8; 32]);
    let mut buf = vec![0; 64 * 1024];
    unsafe {
        BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut hash, None, None, 0).ok().ok()?;
        let done = loop {
            match f.read(&mut buf) {
                Ok(0) => break BCryptFinishHash(hash, &mut out, 0).is_ok(),
                Ok(n) if BCryptHashData(hash, &buf[..n], 0).is_ok() => {}
                _ => break false,
            }
        };
        let _ = BCryptDestroyHash(hash);
        done.then(|| hex(&out))
    }
}

fn disk(path: &Path, e: std::io::Error) -> String {
    format!("Couldn't write {}: {e}. Check free disk space and that antivirus isn't blocking it.", path.display())
}

/// One attempt. `Err((message, worth_retrying))`.
fn attempt(job: &Job, cancel: &AtomicBool, got: &mut u64, on_bytes: &dyn Fn(i64)) -> Result<(), (String, bool)> {
    static SERIAL: AtomicUsize = AtomicUsize::new(0);
    let name = job.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let name = name.trim_end_matches(".new");
    let res = AGENT.get(&job.url).call().map_err(|e| match e {
        ureq::Error::StatusCode(c) => (format!("Couldn't download {name}: the server answered {c}. Try again later."), c >= 500 || c == 429),
        e => (format!("Couldn't download {name}. Check your internet connection and try again. ({e})"), true),
    })?;
    if let Some(dir) = job.path.parent() {
        fs::create_dir_all(dir).map_err(|e| (disk(dir, e), false))?;
    }
    let part = job.path.with_file_name(format!("{name}.{}-{}.part", std::process::id(), SERIAL.fetch_add(1, Relaxed)));
    let result = (|| {
        let mut out = fs::File::create(&part).map_err(|e| (disk(&part, e), false))?;
        let mut body = res.into_body().into_reader();
        let mut hash = Sha1::new();
        let mut buf = vec![0; 32 * 1024];
        loop {
            if cancel.load(Relaxed) {
                return Err((CANCELLED.into(), false));
            }
            let n = body.read(&mut buf).map_err(|e| (format!("The download of {name} broke off. Check your internet connection. ({e})"), true))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| (disk(&part, e), false))?;
            hash.update(&buf[..n]);
            *got += n as u64;
            on_bytes(n as i64);
        }
        drop(out);
        if job.size != 0 && *got != job.size || job.sha1.as_ref().is_some_and(|s| !hex(&hash.finalize()).eq_ignore_ascii_case(s)) {
            return Err((format!("{name} arrived damaged. Try again."), true));
        }
        match fs::rename(&part, &job.path) {
            // A running game can hold the old file open; that's fine if it's already right.
            Err(e) if !job.present() => Err((disk(&job.path, e), false)),
            _ => Ok(()),
        }
    })();
    let _ = fs::remove_file(&part); // gone already after a successful rename
    result
}

pub(crate) fn download(job: &Job, cancel: &AtomicBool, on_bytes: &dyn Fn(i64)) -> Result<(), String> {
    let mut tries = 1;
    loop {
        if cancel.load(Relaxed) {
            return Err(CANCELLED.into());
        }
        let mut got = 0;
        match attempt(job, cancel, &mut got, on_bytes) {
            Ok(()) => return Ok(()),
            Err((msg, retry)) => {
                on_bytes(-(got as i64));
                if !retry || tries == TRIES {
                    return Err(msg);
                }
                thread::sleep(Duration::from_millis(300 << tries));
                tries += 1;
            }
        }
    }
}

/// Downloads every job on a small pool; the first real failure stops the rest.
pub(crate) fn download_all(jobs: &[Job], cancel: &AtomicBool, on_bytes: &(dyn Fn(i64) + Sync)) -> Result<(), String> {
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(None);
    let stop = AtomicBool::new(false);
    let done = AtomicU64::new(0);
    thread::scope(|s| {
        for _ in 0..THREADS.min(jobs.len()) {
            s.spawn(|| {
                while let Some(job) = jobs.get(next.fetch_add(1, Relaxed)) {
                    if cancel.load(Relaxed) || stop.load(Relaxed) {
                        break;
                    }
                    match download(job, cancel, on_bytes) {
                        Ok(()) => {
                            done.fetch_add(1, Relaxed);
                        }
                        Err(e) => {
                            stop.store(true, Relaxed);
                            lock(&failed).get_or_insert(e);
                        }
                    }
                }
            });
        }
    });
    if cancel.load(Relaxed) {
        return Err(CANCELLED.into());
    }
    match lock(&failed).take() {
        Some(e) => Err(e),
        None if done.load(Relaxed) == jobs.len() as u64 => Ok(()),
        None => Err("The download stopped unexpectedly. Try again.".into()),
    }
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Drops repeated paths and files already on disk.
pub(crate) fn missing(jobs: Vec<Job>) -> Vec<Job> {
    let mut seen = HashSet::new();
    jobs.into_iter().filter(|j| seen.insert(j.path.clone()) && !j.present()).collect()
}

fn keep_if_json(new: &Path, path: &Path) -> Result<(), String> {
    let whole = fs::read(new).is_ok_and(|b| {
        if path.extension().is_some_and(|e| e == "xml") {
            b.trim_ascii_end().ends_with(b"</metadata>")
        } else {
            serde_json::from_slice::<serde::de::IgnoredAny>(&b).is_ok()
        }
    });
    if !whole {
        let _ = fs::remove_file(new);
        return Err("The server sent something unreadable. Check your internet connection (a Wi-Fi sign-in page?) and try again.".into());
    }
    fs::rename(new, path).map_err(|e| disk(path, e))
}

pub(crate) const MD5: usize = 0x21; // BCRYPT_*_ALG_HANDLE
pub(crate) const SHA512: usize = 0x61;

/// MD5 or SHA-512 from Windows itself.
pub(crate) fn windows_hash<const N: usize>(algorithm: usize, data: &[u8]) -> Option<[u8; N]> {
    windows::core::link!("bcrypt.dll" "system" fn BCryptHash(algorithm: usize, secret: *const u8, secret_len: u32, input: *const u8, input_len: u32, output: *mut u8, output_len: u32) -> i32);
    let mut out = [0; N];
    let len = u32::try_from(data.len()).ok()?;
    let status = unsafe { BCryptHash(algorithm, std::ptr::null(), 0, data.as_ptr(), len, out.as_mut_ptr(), N as u32) };
    (status == 0).then_some(out)
}

/// One web service call: status and JSON answer (null if empty). Never put secrets in the URL.
pub(crate) fn api(method: &str, url: &str, bearer: Option<&str>, body: Option<(&str, &[u8])>) -> Result<(u16, serde_json::Value), String> {
    let bearer = bearer.map(|token| format!("Bearer {token}"));
    api_as(method, url, bearer.as_deref().map(|b| ("Authorization", b)), body)
}
/// With one header that says who is asking. It never follows the server elsewhere.
pub(crate) fn api_as(method: &str, url: &str, who: Option<(&str, &str)>, body: Option<(&str, &[u8])>) -> Result<(u16, serde_json::Value), String> {
    let offline = |e: ureq::Error| format!("Couldn't reach the server. Check your internet connection and try again. ({e})");
    let mut request = ureq::http::Request::builder().method(method).uri(url).header("Accept", "application/json");
    if let Some((name, value)) = who {
        request = request.header(name, value);
    }
    if let Some((kind, _)) = body {
        request = request.header("Content-Type", kind);
    }
    let request = request.body(body.map_or(&[][..], |b| b.1)).map_err(|_| "Couldn't build the request.".to_string())?;
    let request = AGENT.configure_request(request).max_redirects(if who.is_some() { 0 } else { 10 }).http_status_as_error(false).allow_non_standard_methods(true).build();
    let mut response = AGENT.run(request).map_err(offline)?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(offline)?;
    Ok((status, serde_json::from_str(&text).unwrap_or_default()))
}

/// A tiny text file such as a checksum.
pub(crate) fn text(url: &str) -> Result<String, String> {
    let fail = |e: ureq::Error| match e {
        ureq::Error::StatusCode(c) => format!("Couldn't download it: the server answered {c}. Pick another version."),
        e => format!("Couldn't reach the download server. Check your internet connection and try again. ({e})"),
    };
    AGENT.get(url).call().map_err(fail)?.body_mut().read_to_string().map_err(fail)
}

/// A small metadata file: fetched fresh, or the copy on disk when offline.
/// With a sha1, a matching copy on disk is used without asking the server.
pub(crate) fn cached(url: &str, path: &Path, sha1: Option<&str>) -> Result<Vec<u8>, String> {
    let up_to_date = sha1.is_some_and(|s| matches_sha1(path, s));
    let fetched = if up_to_date {
        Ok(())
    } else {
        // Without a checksum, keep the old copy unless the new one is JSON (captive portals answer with a web page).
        let to = if sha1.is_some() { path.into() } else { path.with_extension("json.new") };
        let job = Job { url: url.into(), path: to, sha1: sha1.map(Into::into), size: 0 };
        // Fail fast if there is a copy to fall back on.
        let never = AtomicBool::new(false);
        let got = if path.is_file() {
            attempt(&job, &never, &mut 0, &|_| {}).map_err(|e| e.0)
        } else {
            download(&job, &never, &|_| {})
        };
        got.and_then(|()| if sha1.is_some() { Ok(()) } else { keep_if_json(&job.path, path) })
    };
    fs::read(path).map_err(|e| fetched.err().unwrap_or_else(|| format!("Couldn't read {}: {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_checked_in_pieces() {
        let f = std::env::temp_dir().join(format!("overgrove-hash-{}", std::process::id()));
        fs::write(&f, vec![b'a'; 1_000_000]).unwrap();
        assert_eq!(sha256_of(&f).unwrap(), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
        fs::remove_file(&f).unwrap();
        assert!(sha256_of(&f).is_none());
    }
}
