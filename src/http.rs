//! HTTPS requests and verified downloads.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use md5::Md5;
use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::tls::{Certificate, RootCerts, TlsConfig};

/// Microsoft's WebView2 catalogue is signed by a root that Linux
/// distributions do not ship, so it is added for that catalogue alone.
const MICROSOFT_ROOT: &[u8] = include_bytes!("../assets/microsoft-root-2011.pem");

fn build(extra: &[u8]) -> Agent {
    let mut roots: Vec<Certificate<'static>> = rustls_native_certs::load_native_certs()
        .certs
        .iter()
        .map(|c| Certificate::from_der(c.as_ref()).to_owned())
        .collect();
    for cert in rustls_pemfile::certs(&mut &extra[..]).flatten() {
        roots.push(Certificate::from_der(cert.as_ref()).to_owned());
    }
    Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::Specific(Arc::new(roots)))
                .build(),
        )
        .user_agent("restudio")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .build()
        .new_agent()
}

pub fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| build(&[]))
}

pub fn microsoft_agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| build(MICROSOFT_ROOT))
}

pub fn get_bytes(url: &str) -> Result<Vec<u8>> {
    let mut res = agent()
        .get(url)
        .call()
        .with_context(|| format!("could not reach {url}"))?;
    res.body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .with_context(|| format!("download of {url} was cut short"))
}

pub enum Checksum<'a> {
    Md5(&'a str),
    Sha256(&'a str),
    /// The publisher gives no checksum for this file.
    Unpublished,
}

enum Hasher {
    Md5(Md5),
    Sha256(Sha256),
    None,
}

impl Hasher {
    fn new(sum: &Checksum) -> Self {
        match sum {
            Checksum::Md5(_) => Self::Md5(Md5::new()),
            Checksum::Sha256(_) => Self::Sha256(Sha256::new()),
            Checksum::Unpublished => Self::None,
        }
    }
    fn update(&mut self, bytes: &[u8]) {
        match self {
            Self::Md5(h) => h.update(bytes),
            Self::Sha256(h) => h.update(bytes),
            Self::None => {}
        }
    }
    fn matches(self, sum: &Checksum) -> bool {
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        match (self, sum) {
            (Self::Md5(h), Checksum::Md5(want)) => hex(&h.finalize()).eq_ignore_ascii_case(want),
            (Self::Sha256(h), Checksum::Sha256(want)) => {
                hex(&h.finalize()).eq_ignore_ascii_case(want)
            }
            _ => true,
        }
    }
}

pub fn file_matches(path: &Path, sum: &Checksum) -> Result<bool> {
    let mut file = File::open(path)?;
    let mut hasher = Hasher::new(sum);
    let mut buf = vec![0; 128 * 1024];
    loop {
        match file.read(&mut buf)? {
            0 => return Ok(hasher.matches(sum)),
            n => hasher.update(&buf[..n]),
        }
    }
}

/// Downloads `url` to `dest`, which only ever holds a complete, verified file.
pub fn download(
    agent: &Agent,
    url: &str,
    dest: &Path,
    sum: &Checksum,
    progress: &(dyn Fn(u64) + Sync),
) -> Result<()> {
    let mut last = None;
    for attempt in 0..3u64 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(attempt));
        }
        match download_once(agent, url, dest, sum, progress) {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
    }
    Err(last.expect("at least one attempt")).with_context(|| format!("could not download {url}"))
}

fn download_once(
    agent: &Agent,
    url: &str,
    dest: &Path,
    sum: &Checksum,
    progress: &(dyn Fn(u64) + Sync),
) -> Result<()> {
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir)?;
    }
    let partial = dest.with_extension("part");
    let mut res = agent.get(url).call()?;
    let expected: Option<u64> = res
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse().ok());
    let mut body = res.body_mut().as_reader();
    let mut out = File::create(&partial)?;
    let mut hasher = Hasher::new(sum);
    let mut buf = vec![0; 128 * 1024];
    let mut total = 0u64;
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        hasher.update(&buf[..n]);
        total += n as u64;
        progress(total);
    }
    if expected.is_some_and(|e| e != total) {
        bail!("the download was cut short");
    }
    if !hasher.matches(sum) {
        let _ = fs::remove_file(&partial);
        bail!("the downloaded file does not match its published checksum");
    }
    fs::rename(&partial, dest)?;
    Ok(())
}
