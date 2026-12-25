//! Everything Studio needs around it, and opening Studio itself.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::colours;
use crate::config::{Config, Renderer};
use crate::event::{Sink, step};
use crate::http::{self, Checksum};
use crate::store::{Store, Task, write_atomic};
use crate::update;
use crate::wine::{self, STUDIO, Wine};
use crate::wordmark;

const DXVK: (&str, &str, &str) = ("doitsujin/dxvk", "v3.2.1", "dxvk-3.2.1.tar.gz");
const DXVK_SAREK: (&str, &str, &str) = (
    "pythonlover02/DXVK-Sarek",
    "v1.15.0",
    "dxvk-sarek-1.15.0.tar.gz",
);
const DXVK_DLLS: [&str; 5] = [
    "d3d8.dll",
    "d3d9.dll",
    "d3d10core.dll",
    "d3d11.dll",
    "dxgi.dll",
];

/// How long a downloaded Wine is used before asking for a newer one.
const WINE_AGE: Duration = Duration::from_secs(6 * 24 * 60 * 60);

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

impl GithubAsset {
    fn fetch(&self, dest: &Path) -> Result<()> {
        let sum = match self
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
        {
            Some(hex) => Checksum::Sha256(hex),
            None => Checksum::Unpublished,
        };
        http::download(
            http::agent(),
            &self.browser_download_url,
            dest,
            &sum,
            &|_| {},
        )
    }
}

fn github(repo: &str, which: &str) -> Result<GithubRelease> {
    let body = http::get_bytes(&format!(
        "https://api.github.com/repos/{repo}/releases/{which}"
    ))?;
    serde_json::from_slice(&body).context("GitHub sent an unreadable release answer")
}

/// The Wine folder to use, if one is installed.
pub fn wine_root(store: &Store, config: &Config) -> Option<PathBuf> {
    let root = match &config.wine {
        Some(w) => w.clone(),
        None => store.paths.wine().join("current"),
    };
    Wine::is_usable(&root).then_some(root)
}

/// Installs or refreshes the managed Wine. The caller holds [`Task::Launch`]. Does nothing for a Wine of the user's own.
pub fn update_wine(store: &Store, config: &Config, sink: Sink) -> Result<()> {
    if let Some(own) = &config.wine {
        if !Wine::is_usable(own) {
            bail!("{} does not contain bin/wine", own.display());
        }
        return Ok(());
    }
    let dir = store.paths.wine();
    let link = dir.join("current");
    let installed = wine_root(store, config).is_some();
    let stamp = dir.join("checked");
    let fresh = fs::metadata(&stamp)
        .and_then(|m| m.modified())
        .is_ok_and(|t| {
            SystemTime::now()
                .duration_since(t)
                .is_ok_and(|a| a < WINE_AGE)
        });
    if installed && (fresh || wine::studio_running(&store.paths.prefix())) {
        return Ok(());
    }
    step(sink, "Looking for the newest Wine for Studio");
    let release = github("vinegarhq/kombucha", "latest")?;
    if release.tag_name.contains('/') || release.tag_name.starts_with('.') {
        bail!("unexpected Wine version name: {}", release.tag_name);
    }
    let target = dir.join(&release.tag_name);
    if !Wine::is_usable(&target) {
        let asset = release
            .assets
            .iter()
            .find(|a| a.name.ends_with(".tar.xz"))
            .context("the newest Wine release has no download")?;
        step(sink, format!("Downloading Wine {}", release.tag_name));
        let archive = store.paths.cache.join("wine.tar.xz");
        asset.fetch(&archive)?;
        step(sink, format!("Unpacking Wine {}", release.tag_name));
        let staging = dir.join(".staging");
        let _ = fs::remove_dir_all(&staging);
        fs::create_dir_all(&staging)?;
        tar::Archive::new(xz2::read::XzDecoder::new(File::open(&archive)?)).unpack(&staging)?;
        let root = std::iter::once(staging.clone())
            .chain(fs::read_dir(&staging)?.flatten().map(|e| e.path()))
            .find(|p| Wine::is_usable(p))
            .context("the Wine download does not contain bin/wine")?;
        let _ = fs::remove_dir_all(&target);
        fs::rename(root, &target)?;
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_file(&archive);
    }
    let old = fs::read_link(&link).ok();
    let tmp = dir.join(".current");
    let _ = fs::remove_file(&tmp);
    std::os::unix::fs::symlink(&release.tag_name, &tmp)?;
    fs::rename(&tmp, &link)?;
    write_atomic(&stamp, b"")?;
    if let Some(old) = old.filter(|o| o.as_os_str() != release.tag_name.as_str()) {
        let _ = fs::remove_dir_all(dir.join(old));
    }
    Ok(())
}

/// Changes one picture of Studio's sign-in page. Signing in is still Roblox's.
fn change_picture(file: &Path, change: fn(&[u8]) -> Result<Option<Vec<u8>>>) -> Result<()> {
    // Roblox may move or drop the picture. Studio then keeps its own look.
    if !file.is_file() {
        return Ok(());
    }
    if let Some(changed) = change(&fs::read(file)?)? {
        // Replaces the file, because other versions may share the old one.
        write_atomic(file, &changed)?;
    }
    Ok(())
}

/// Studio is moving its settings from its own folder to the user's. Older
/// versions, which "Use this version" can bring back, only read the first.
fn write_flags(config: &Config, studio: &Path, prefix: &Path) -> Result<()> {
    const FILE: &str = "ClientSettings/ClientAppSettings.json";
    let flags = serde_json::to_vec_pretty(&config.flags()?)?;
    write_atomic(&studio.join(FILE), &flags)?;
    let users = prefix.join("drive_c/users");
    for user in fs::read_dir(users).into_iter().flatten().flatten() {
        if user.file_name() != "Public" && user.path().is_dir() {
            write_atomic(&user.path().join("AppData/Local/Roblox").join(FILE), &flags)?;
        }
    }
    Ok(())
}

/// Puts the chosen Direct3D translation next to Studio, which loads it from there.
fn apply_renderer(store: &Store, config: &Config, studio: &Path, sink: Sink) -> Result<()> {
    let wanted = match config.renderer {
        Renderer::Dxvk => Some(DXVK),
        Renderer::DxvkSarek => Some(DXVK_SAREK),
        Renderer::Vulkan | Renderer::Opengl => None,
    };
    let marker = studio.join(".dxvk");
    let present = fs::read_to_string(&marker).ok();
    if present.as_deref() == wanted.map(|w| w.2) {
        return Ok(());
    }
    let source = match wanted {
        Some(w) => Some(fetch_dxvk(store, w, sink)?),
        None => None,
    };
    let _ = fs::remove_file(&marker);
    for dll in DXVK_DLLS {
        // Remove first: the file may be shared with another version.
        let to = studio.join(dll);
        if to.exists() {
            fs::remove_file(&to)?;
        }
        if let Some(from) = source.as_ref().map(|s| s.join(dll)).filter(|f| f.exists()) {
            fs::copy(from, &to)?;
        }
    }
    if let Some(w) = wanted {
        fs::write(&marker, w.2)?;
    }
    Ok(())
}

fn fetch_dxvk(store: &Store, (repo, tag, file): (&str, &str, &str), sink: Sink) -> Result<PathBuf> {
    let dir = store.paths.dxvk().join(file.trim_end_matches(".tar.gz"));
    if dir.join("d3d11.dll").exists() {
        return Ok(dir);
    }
    step(sink, "Downloading the graphics layer");
    let release = github(repo, &format!("tags/{tag}"))?;
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == file)
        .with_context(|| format!("{repo} {tag} has no {file}"))?;
    let archive = store.paths.cache.join(file);
    asset.fetch(&archive)?;
    let staging = store.paths.dxvk().join(".staging");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(File::open(&archive)?));
    for entry in tar.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let is_x64 = path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|d| d == "x64");
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if is_x64 && DXVK_DLLS.contains(&name) {
            std::io::copy(&mut entry, &mut File::create(staging.join(name))?)?;
        }
    }
    let _ = fs::remove_dir_all(&dir);
    fs::rename(&staging, &dir)?;
    let _ = fs::remove_file(&archive);
    Ok(dir)
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EdgeFile {
    url: String,
    file_id: String,
    hashes: EdgeHashes,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EdgeHashes {
    /// Base64, unlike everyone else.
    sha256: String,
}

fn webview_installed(wine: &Wine, version: &str) -> bool {
    wine.prefix
        .join("drive_c/Program Files (x86)/Microsoft/EdgeWebView/Application")
        .join(version)
        .is_dir()
}

/// Studio's built-in browser, used for signing in and a few panels.
fn install_webview(store: &Store, wine: &Wine, version: &str, sink: Sink) -> Result<()> {
    if version.is_empty() || webview_installed(wine, version) {
        return Ok(());
    }
    if !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        bail!("{version:?} is not a WebView2 version");
    }
    step(sink, "Installing Studio's built-in browser");
    let mut res = http::microsoft_agent()
        .post(format!(
            "https://msedge.api.cdp.microsoft.com/api/v1.1/contents/Browser/namespaces/Default/\
             names/msedge-stable-win-x64/versions/{version}/files?action=GenerateDownloadInfo"
        ))
        .content_type("application/json")
        .send_empty()?;
    let files: Vec<EdgeFile> = serde_json::from_slice(&res.body_mut().read_to_vec()?)?;
    // "MicrosoftEdge_X64_<version>.exe" is the full runtime. Patches name two versions.
    let file = files
        .iter()
        .find(|f| f.file_id.trim_end_matches(".exe").split('_').count() == 3)
        .context("Microsoft no longer offers this WebView2 version")?;
    let hex = base64_to_hex(&file.hashes.sha256).context("Microsoft sent a bad checksum")?;
    let installer = store.paths.cache.join(format!("webview-{version}.exe"));
    http::download(
        http::microsoft_agent(),
        &file.url,
        &installer,
        &Checksum::Sha256(&hex),
        &|_| {},
    )?;
    let path = wine::windows_path(&installer);
    let result = wine.run_quiet(
        "installing Studio's built-in browser",
        [
            &path,
            "--msedgewebview",
            "--do-not-launch-msedge",
            "--system-level",
        ],
    );
    let _ = fs::remove_file(&installer);
    result
}

fn base64_to_hex(text: &str) -> Option<String> {
    let mut hex = String::new();
    let (mut acc, mut bits) = (0u32, 0);
    for b in text.trim_end_matches('=').bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6 | u32::from(v)) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            hex.push_str(&format!("{:02x}", (acc >> bits) & 0xff));
        }
    }
    Some(hex)
}

/// Whether opening Studio would first have to download something large.
pub fn needs_setup(store: &Store, config: &Config) -> bool {
    wine_root(store, config).is_none() || !store.state().is_ok_and(|s| s.current.is_some())
}

/// Opens Studio and returns once it closes. `started` runs when it is up.
pub fn open(
    store: &Store,
    config: &Config,
    args: &[String],
    sink: Sink,
    started: &dyn Fn(),
) -> Result<ExitStatus> {
    let already_running = wine::studio_running(&store.paths.prefix());
    if store.state()?.current.is_none() && update::check(store, sink)? == update::Outcome::Busy {
        step(sink, "Waiting for the first download to finish");
        drop(store.lock(Task::Update)?);
    }

    let lock = store.lock(Task::Launch)?;
    let (_, state) = store.change(|s| Ok(!already_running && s.promote()))?;
    let release = state.current.context("Studio is not installed yet")?;
    let studio = store.paths.build(&release.guid);

    if !already_running
        && let Err(e) = update_wine(store, config, sink)
        && wine_root(store, config).is_none()
    {
        return Err(e.context("Studio needs Wine, and it could not be installed"));
    }
    let root = wine_root(store, config).context("Wine is not installed")?;
    let wine = Wine::new(root, store.paths.prefix(), config);

    if !already_running {
        step(sink, "Preparing Windows files");
        wine.prepare()?;
        wine.import(wine::START_SETTINGS)?;
        apply_renderer(store, config, &studio, sink)?;
        write_flags(config, &studio, &store.paths.prefix())?;
        // Only looks, so nothing that goes wrong here may keep Studio closed.
        for (name, change) in [
            (update::WORDMARK, wordmark::rename as fn(&[u8]) -> _),
            (update::BACKGROUND, wordmark::purple),
        ] {
            if let Err(e) = change_picture(&studio.join(name), change) {
                eprintln!("restudio: {name} was left as it is: {e:#}");
            }
        }
        if let Err(e) = colours::apply(&studio.join(STUDIO), config) {
            eprintln!("restudio: Studio keeps its own colours: {e:#}");
        }
        // Studio falls back to signing in through the normal browser.
        if let Err(e) = install_webview(store, &wine, &config.webview, sink) {
            step(
                sink,
                format!("Continuing without the built-in browser: {e:#}"),
            );
        }
    }

    step(sink, format!("Opening Studio {}", release.version));
    let mut command = wine.command(
        std::iter::once(wine::windows_path(&studio.join(STUDIO)))
            .chain(args.iter().map(|a| studio_argument(a))),
    );
    if !already_running {
        command = wrap(command, &config.launcher);
    }
    // Written by Studio directly, so it keeps running if ReStudio is closed.
    let errors = if already_running {
        Stdio::null()
    } else {
        Stdio::from(new_log(&store.paths.log())?)
    };
    command
        .current_dir(&studio)
        .stdout(Stdio::null())
        .stderr(errors);
    let mut child = command.spawn().context("Studio could not be started")?;
    drop(lock);
    started();

    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        std::thread::sleep(Duration::from_millis(500));
        if !already_running {
            limit_log(&store.paths.log());
        }
    }
}

fn wrap(command: std::process::Command, launcher: &str) -> std::process::Command {
    let mut words = launcher.split_whitespace();
    let Some(first) = words.next() else {
        return command;
    };
    let mut wrapped = std::process::Command::new(first);
    wrapped
        .args(words)
        .arg(command.get_program())
        .args(command.get_args());
    for (k, v) in command.get_envs() {
        match v {
            Some(v) => wrapped.env(k, v),
            None => wrapped.env_remove(k),
        };
    }
    wrapped.stdin(Stdio::null());
    wrapped
}

/// Links go to Studio untouched. Files need the path Wine knows them by.
fn studio_argument(arg: &str) -> String {
    match fs::canonicalize(arg) {
        Ok(path) if !arg.starts_with("roblox-studio") => wine::windows_path(&path),
        _ => arg.to_owned(),
    }
}

/// Size at which the log starts over.
const LOG_LIMIT: u64 = 64 * 1024 * 1024;

fn new_log(path: &Path) -> Result<File> {
    fs::create_dir_all(path.parent().context("log has no folder")?)?;
    File::create(path)?;
    // Appending lets the file be emptied while Studio still writes to it.
    Ok(File::options().append(true).open(path)?)
}

/// Looks for new versions until Studio closes.
///
/// This is a process of its own, so that no window has to stay in memory.
pub fn watch(store: &Store) -> Result<()> {
    const LOOK: Duration = Duration::from_secs(5);
    const CHECK: Duration = Duration::from_secs(5 * 60);
    let Some(_only_one) = store.try_lock(Task::Watch)? else {
        return Ok(());
    };
    let mut checked: Option<Instant> = None;
    // Studio may still be starting.
    std::thread::sleep(LOOK);
    while wine::studio_running(&store.paths.prefix()) {
        limit_log(&store.paths.log());
        if checked.is_none_or(|t| t.elapsed() >= CHECK) {
            // Offline is not a problem here. The next look may work.
            let _ = update::check(store, &|_| {});
            checked = Some(Instant::now());
        }
        std::thread::sleep(LOOK);
    }
    Ok(())
}

/// Starts [`watch`] on its own.
pub fn start_watching() -> Result<()> {
    use std::os::unix::process::CommandExt;
    Command::new(std::env::current_exe()?)
        .arg("watch")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    Ok(())
}

fn limit_log(path: &Path) {
    if fs::metadata(path).is_ok_and(|m| m.len() > LOG_LIMIT) {
        let _ = File::options()
            .write(true)
            .open(path)
            .and_then(|f| f.set_len(0));
    }
}

/// Studio's own messages arrive wrapped in Wine's debug format:
/// `0024:warn:debugstr:OutputDebugStringA "2026-…Z,0.1,ab,6 [FLog::X] text"`.
pub fn clean_line(line: &str) -> Option<String> {
    let Some((_, message)) = line.split_once("OutputDebugStringA \"") else {
        return (!line.is_empty()).then(|| line.to_owned());
    };
    let message = message.strip_suffix('"').unwrap_or(message);
    let message = message
        .trim_end_matches("\\n")
        .trim_end_matches("\\r")
        .trim();
    let text = match message.split_once(" [") {
        Some((head, rest)) if head.contains(',') => {
            let level = head.rsplit(',').next().unwrap_or_default();
            let level = if ["Warning", "Error", "Critical"].contains(&level) {
                format!("{level}: ")
            } else {
                String::new()
            };
            format!("{level}[{rest}")
        }
        _ => message.to_owned(),
    };
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_messages_are_unwrapped() {
        let l = r#"0024:warn:debugstr:OutputDebugStringA "2026-04-27T14:57:01.636Z,0.63,1f,6,Warning [FLog::Net] slow\n""#;
        assert_eq!(clean_line(l).unwrap(), "Warning: [FLog::Net] slow");
        let l = r#"0024:warn:debugstr:OutputDebugStringA "2026-04-27T14:57:01.636Z,0.63,1f,6 [FLog::Net] ok""#;
        assert_eq!(clean_line(l).unwrap(), "[FLog::Net] ok");
        assert_eq!(
            clean_line(r#"0024:warn:debugstr:OutputDebugStringA "\n""#),
            None
        );
        assert_eq!(
            clean_line("wine: something broke").unwrap(),
            "wine: something broke"
        );
    }

    #[test]
    fn a_full_log_starts_over_while_studio_keeps_writing() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("studio.log");
        let mut log = new_log(&path).unwrap();
        log.set_len(LOG_LIMIT + 1).unwrap();
        limit_log(&path);
        log.write_all(b"next").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"next");
    }

    #[test]
    fn the_name_changes_in_one_version_only() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        let file = |root: &Path| root.join(update::WORDMARK);
        for root in [&old, &new] {
            fs::create_dir_all(file(root).parent().unwrap()).unwrap();
        }
        let theirs = wordmark::tests::sample_logo();
        fs::write(file(&old), &theirs).unwrap();
        fs::hard_link(file(&old), file(&new)).unwrap();
        change_picture(&file(&new), wordmark::rename).unwrap();
        assert_eq!(fs::read(file(&old)).unwrap(), theirs);
        assert_ne!(fs::read(file(&new)).unwrap(), theirs);
        fs::remove_file(file(&old)).unwrap();
        change_picture(&file(&old), wordmark::rename).unwrap();
        assert!(!file(&old).exists());
    }

    #[test]
    fn flags_reach_both_places_studio_reads() {
        let dir = tempfile::tempdir().unwrap();
        let (studio, prefix) = (dir.path().join("studio"), dir.path().join("prefix"));
        for user in ["Public", "me"] {
            fs::create_dir_all(prefix.join("drive_c/users").join(user)).unwrap();
        }
        write_flags(&Config::default(), &studio, &prefix).unwrap();
        let file = "ClientSettings/ClientAppSettings.json";
        assert!(studio.join(file).exists());
        let users = prefix.join("drive_c/users");
        assert!(users.join("me/AppData/Local/Roblox").join(file).exists());
        assert!(!users.join("Public/AppData").exists());
    }

    #[test]
    fn microsoft_checksums_are_converted() {
        // sha256 of nothing.
        assert_eq!(
            base64_to_hex("47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=").unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert!(base64_to_hex("!!").is_none());
    }

    #[test]
    fn links_pass_through_and_files_are_translated() {
        let link = "roblox-studio:1+launchmode:edit";
        assert_eq!(studio_argument(link), link);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().canonicalize().unwrap().join("my place.rbxl");
        fs::write(&file, "").unwrap();
        assert!(studio_argument(file.to_str().unwrap()).starts_with("Z:\\"));
        assert_eq!(studio_argument("-task"), "-task");
    }

    #[test]
    fn a_launcher_keeps_the_command_and_its_environment() {
        let mut c = std::process::Command::new("wine");
        c.arg("a b").env("K", "V");
        let w = wrap(c, "gamemoderun --x");
        assert_eq!(w.get_program(), "gamemoderun");
        assert_eq!(w.get_args().collect::<Vec<_>>(), ["--x", "wine", "a b"]);
        assert!(w.get_envs().any(|(k, _)| k == "K"));
    }

    #[test]
    fn switching_renderer_does_not_touch_the_other_version() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(crate::paths::Paths::under(dir.path()));
        let layer = store.paths.dxvk().join("dxvk-3.2.1");
        fs::create_dir_all(&layer).unwrap();
        fs::write(layer.join("d3d11.dll"), "dxvk").unwrap();
        let studio = dir.path().join("studio");
        fs::create_dir_all(&studio).unwrap();
        apply_renderer(&store, &Config::default(), &studio, &|_| {}).unwrap();
        let shared = dir.path().join("shared.dll");
        fs::hard_link(studio.join("d3d11.dll"), &shared).unwrap();
        let gl = Config {
            renderer: Renderer::Opengl,
            ..Default::default()
        };
        apply_renderer(&store, &gl, &studio, &|_| {}).unwrap();
        assert!(!studio.join("d3d11.dll").exists());
        assert_eq!(fs::read_to_string(shared).unwrap(), "dxvk");
    }
}
