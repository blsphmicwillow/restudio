//! What Roblox publishes: the newest Studio, its packages, and where each goes.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::http;

const VERSION_URL: &str = "https://clientsettingscdn.roblox.com/v2/client-version/WindowsStudio64";
const MIRRORS: [&str; 2] = [
    "https://setup.rbxcdn.com",
    "https://roblox-setup.cachefly.net",
];

/// Roblox's own installer is listed as a package, but Studio does not need it.
const INSTALLER: &str = "RobloxStudioInstaller.exe";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    #[serde(rename = "clientVersionUpload")]
    pub guid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub md5: String,
    /// Size of the download in bytes.
    pub download: u64,
    /// Size once unpacked.
    pub unpacked: u64,
}

pub fn valid_guid(guid: &str) -> bool {
    guid.strip_prefix("version-")
        .is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn latest() -> Result<Release> {
    parse_release(&http::get_bytes(VERSION_URL)?)
}

fn parse_release(body: &[u8]) -> Result<Release> {
    let r: Release =
        serde_json::from_slice(body).context("Roblox sent an unreadable version answer")?;
    // The identifier becomes a directory name and part of a URL.
    if !valid_guid(&r.guid) {
        bail!("Roblox sent an unexpected version identifier: {:?}", r.guid);
    }
    Ok(r)
}

/// One Studio version as published on a download server that answers for it.
pub struct Published {
    mirror: &'static str,
    guid: String,
    pub packages: Vec<Package>,
}

impl Published {
    pub fn find(guid: &str) -> Result<Self> {
        let mut last = None;
        for mirror in MIRRORS {
            match http::get_bytes(&url(mirror, guid, "rbxPkgManifest.txt")) {
                Ok(body) => {
                    return Ok(Self {
                        mirror,
                        guid: guid.to_owned(),
                        packages: parse_manifest(&String::from_utf8_lossy(&body))?,
                    });
                }
                Err(e) => last = Some(e),
            }
        }
        Err(last.expect("there is at least one mirror"))
    }

    pub fn url(&self, package: &str) -> String {
        url(self.mirror, &self.guid, package)
    }

    /// Which folder each package unpacks into. Only the installer knows.
    pub fn folders(&self) -> Result<BTreeMap<String, String>> {
        find_folders(&http::get_bytes(&self.url(INSTALLER))?)
            .context("the package folder list is missing from Roblox's installer")
    }
}

fn url(mirror: &str, guid: &str, package: &str) -> String {
    format!("{mirror}/channel/common/{guid}-{package}")
}

pub fn parse_manifest(text: &str) -> Result<Vec<Package>> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    match lines.next() {
        Some("v0") => {}
        other => bail!("unknown package list format: {other:?}"),
    }
    let rest: Vec<&str> = lines.collect();
    if rest.is_empty() || !rest.len().is_multiple_of(4) {
        bail!("the package list is incomplete");
    }
    let mut packages = Vec::with_capacity(rest.len() / 4);
    for c in rest.as_chunks::<4>().0 {
        let md5 = c[1].to_ascii_lowercase();
        // The checksum names a file in the download cache.
        if md5.len() != 32 || !md5.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("the package list has a bad checksum for {}", c[0]);
        }
        if c[0].contains(['/', '\\']) {
            bail!("the package list has a bad name: {}", c[0]);
        }
        if c[0] == INSTALLER {
            continue;
        }
        packages.push(Package {
            name: c[0].to_owned(),
            md5,
            download: c[2].parse().context("bad package size")?,
            unpacked: c[3].parse().context("bad package size")?,
        });
    }
    Ok(packages)
}

/// The installer embeds the folder list as a NUL-terminated JSON object.
fn find_folders(exe: &[u8]) -> Option<BTreeMap<String, String>> {
    let mut from = 0;
    while let Some(at) = exe[from..].windows(3).position(|w| w == b"\0{\"") {
        let start = from + at + 1;
        let end = start + exe[start..].iter().position(|&b| b == 0)?;
        if let Ok(map) = serde_json::from_slice::<BTreeMap<String, String>>(&exe[start..end])
            && map.keys().any(|k| k == "RobloxStudio.zip")
        {
            return Some(map);
        }
        from = start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUM: &str = "9e6ce8a71b433d3e6802b3438b418c2d";

    #[test]
    fn reads_the_version_answer() {
        let r = parse_release(br#"{"version":"0.751.0.7511605","clientVersionUpload":"version-f5b76192db064e09","bootstrapperVersion":""}"#).unwrap();
        assert_eq!(r.version, "0.751.0.7511605");
        assert_eq!(r.guid, "version-f5b76192db064e09");
    }

    #[test]
    fn refuses_a_version_identifier_that_could_escape_the_builds_folder() {
        for bad in ["version-../../etc", "", "version-", "hidden"] {
            let body = format!(r#"{{"version":"1","clientVersionUpload":"{bad}"}}"#);
            assert!(parse_release(body.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn reads_the_package_list_without_the_installer() {
        let text = format!(
            "v0\r\nA.zip\r\n{SUM}\r\n407\r\n388\r\nRobloxStudioInstaller.exe\r\n{SUM}\r\n1\r\n1\r\n"
        );
        let p = parse_manifest(&text).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(
            (p[0].name.as_str(), p[0].download, p[0].unpacked),
            ("A.zip", 407, 388)
        );
    }

    #[test]
    fn refuses_a_damaged_package_list() {
        assert!(parse_manifest("").is_err());
        assert!(parse_manifest("v1\r\n").is_err());
        assert!(parse_manifest("v0\r\n").is_err());
        assert!(parse_manifest(&format!("v0\r\nA.zip\r\n{SUM}\r\n407\r\n")).is_err());
        assert!(parse_manifest("v0\r\nA.zip\r\n../../x\r\n1\r\n1\r\n").is_err());
        assert!(parse_manifest(&format!("v0\r\n../A.zip\r\n{SUM}\r\n1\r\n1\r\n")).is_err());
    }

    #[test]
    fn finds_the_folder_list_after_unrelated_json() {
        let mut exe = b"MZ\0{\"other\":\"x\"}\0junk\0{\"broken\0".to_vec();
        exe.extend(
            b"\0{\"RobloxStudio.zip\":\"\",\"content-sky.zip\":\"content\\\\sky\\\\\"}\0tail",
        );
        assert_eq!(
            find_folders(&exe).unwrap()["content-sky.zip"],
            "content\\sky\\"
        );
        assert!(find_folders(b"nothing here").is_none());
    }
}
