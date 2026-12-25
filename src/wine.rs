//! Running Windows programs in ReStudio's own Wine prefix.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, bail};

use crate::config::{Config, Renderer};
use crate::store::write_atomic;

pub const STUDIO: &str = "RobloxStudioBeta.exe";

pub struct Wine {
    root: PathBuf,
    pub prefix: PathBuf,
    env: Vec<(String, String)>,
}

impl Wine {
    pub fn new(root: PathBuf, prefix: PathBuf, config: &Config) -> Self {
        Self {
            env: environment(config),
            root,
            prefix,
        }
    }

    pub fn is_usable(root: &Path) -> bool {
        root.join("bin/wine").is_file()
    }

    fn program(&self, name: &str) -> Command {
        let mut c = Command::new(self.root.join("bin").join(name));
        c.envs(self.env.iter().map(|(k, v)| (k, v)))
            .env("WINEPREFIX", &self.prefix)
            .stdin(Stdio::null());
        c
    }

    pub fn command<S: AsRef<OsStr>>(&self, args: impl IntoIterator<Item = S>) -> Command {
        let mut c = self.program("wine");
        c.args(args);
        c
    }

    fn run(&self, what: &str, mut command: Command) -> Result<()> {
        let status = command
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .with_context(|| format!("Wine could not start while {what}"))?;
        if !status.success() {
            bail!("Wine failed while {what} ({status})");
        }
        Ok(())
    }

    pub fn run_quiet<S: AsRef<OsStr>>(
        &self,
        what: &str,
        args: impl IntoIterator<Item = S>,
    ) -> Result<()> {
        self.run(what, self.command(args))
    }

    /// Creates the prefix, or brings it up to date after Wine changed.
    pub fn prepare(&self) -> Result<()> {
        if self.is_current() {
            return Ok(());
        }
        fs::create_dir_all(&self.prefix)?;
        let mut boot = self.command(["wineboot", "--update"]);
        // Without a display Wine cannot show its "updating" dialog.
        boot.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
        self.run("setting up Windows files", boot)?;
        // That server has no display either, so the next program needs a new one.
        self.stop();
        self.import(BASE_SETTINGS)
    }

    /// Wine stores the age of its `wine.inf` in every prefix it sets up.
    fn is_current(&self) -> bool {
        let stamp = fs::read_to_string(self.prefix.join(".update-timestamp")).ok();
        let inf = fs::metadata(self.root.join("share/wine/wine.inf"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        match (stamp, inf) {
            (Some(s), Some(i)) => s.trim() == "disable" || s.trim().parse() == Ok(i.as_secs()),
            // A system Wine may keep wine.inf elsewhere. An existing prefix will do.
            (Some(_), None) => true,
            (None, _) => false,
        }
    }

    pub fn import(&self, registry: &str) -> Result<()> {
        let file = self.prefix.join("restudio.reg");
        write_atomic(&file, registry.as_bytes())?;
        self.run_quiet(
            "saving Windows settings",
            ["regedit", "/S", &windows_path(&file)],
        )
    }

    pub fn stop(&self) {
        let _ = self
            .program("wineserver")
            .arg("--kill")
            .stderr(Stdio::null())
            .status();
        let _ = self
            .program("wineserver")
            .arg("--wait")
            .stderr(Stdio::null())
            .status();
    }
}

/// Whether Studio is running in this prefix, whoever started it.
pub fn studio_running(prefix: &Path) -> bool {
    let marker = format!("WINEPREFIX={}", prefix.display());
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc::getuid() };
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .any(|p| {
            let dir = p.path();
            fs::metadata(&dir).is_ok_and(|m| m.uid() == uid)
                && fs::read(dir.join("cmdline")).is_ok_and(|c| contains(&c, STUDIO.as_bytes()))
                && fs::read(dir.join("environ"))
                    .is_ok_and(|e| e.split(|&b| b == 0).any(|v| v == marker.as_bytes()))
        })
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Wine exposes the whole file system as drive Z.
pub fn windows_path(path: &Path) -> String {
    format!("Z:{}", path.display().to_string().replace('/', "\\"))
}

const BASE_SETTINGS: &str = "Windows Registry Editor Version 5.00\r\n\r\n\
[HKEY_CURRENT_USER\\Software\\Wine\\AppDefaults\\msedgewebview2.exe]\r\n\
\"Version\"=\"win7\"\r\n";

/// The built-in browser runs its graphics and network inside its main process,
/// because Wine cannot share the browser's 400 MB of code between processes.
/// It ignores the environment variable and the user's own key for this.
///
/// Studio is dark unless its own settings say otherwise. The colours are what
/// Windows fills a window with before Studio draws, which shows while resizing.
pub const START_SETTINGS: &str = "Windows Registry Editor Version 5.00\r\n\r\n\
[HKEY_LOCAL_MACHINE\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments]\r\n\
\"RobloxStudioBeta.exe\"=\"--in-process-gpu --renderer-process-limit=1 --enable-features=NetworkServiceInProcess2\"\r\n\r\n\
[HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize]\r\n\
\"AppsUseLightTheme\"=dword:00000000\r\n\
\"SystemUsesLightTheme\"=dword:00000000\r\n\r\n\
[HKEY_CURRENT_USER\\Control Panel\\Colors]\r\n\
\"ActiveBorder\"=\"27 25 32\"\r\n\
\"InactiveBorder\"=\"27 25 32\"\r\n\
\"AppWorkSpace\"=\"27 25 32\"\r\n\
\"Window\"=\"27 25 32\"\r\n\
\"WindowText\"=\"244 241 250\"\r\n\
\"WindowFrame\"=\"61 54 80\"\r\n\
\"ButtonFace\"=\"43 38 56\"\r\n\
\"ButtonText\"=\"244 241 250\"\r\n\
\"ButtonHilight\"=\"61 54 80\"\r\n\
\"ButtonLight\"=\"56 49 72\"\r\n\
\"ButtonShadow\"=\"22 20 28\"\r\n\
\"ButtonDkShadow\"=\"15 13 19\"\r\n\
\"GrayText\"=\"150 142 166\"\r\n\
\"Menu\"=\"43 38 56\"\r\n\
\"MenuBar\"=\"43 38 56\"\r\n\
\"MenuText\"=\"244 241 250\"\r\n\
\"InfoWindow\"=\"43 38 56\"\r\n\
\"InfoText\"=\"244 241 250\"\r\n\
\"Scrollbar\"=\"43 38 56\"\r\n";

fn environment(config: &Config) -> Vec<(String, String)> {
    // With `Vulkan`, Studio falls back to Direct3D on cards it does not accept.
    // Wine's OpenGL translation shows that. Its Vulkan one stays black.
    let vulkan = matches!(config.renderer, Renderer::Dxvk | Renderer::DxvkSarek);
    let mut overrides = "dxdiagn,winemenubuilder.exe,mscoree,mshtml=".to_owned();
    if vulkan {
        overrides.push_str(";d3d9,d3d10core,d3d11,dxgi=n,b");
    }
    let mut env = vec![
        // Studio's own log arrives through Wine's debug strings.
        (
            "WINEDEBUG",
            "fixme-all,err-kerberos,err-ntlm,err-combase,warn+debugstr".to_owned(),
        ),
        ("WINEDLLOVERRIDES", overrides),
        (
            "WINE_D3D_CONFIG",
            format!("renderer={}", if vulkan { "vulkan" } else { "gl" }),
        ),
        // Studio gives up on a server after 3 seconds, which is as long as Linux
        // can wait for a DNS server that is down before it asks the next one.
        ("RES_OPTIONS", "timeout:1 attempts:3".to_owned()),
        ("DXVK_LOG_LEVEL", "warn".to_owned()),
        ("DXVK_LOG_PATH", "none".to_owned()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect::<Vec<_>>();
    // Later entries win, so the user's own values override these.
    env.extend(config.env.clone());
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_files_become_windows_paths() {
        assert_eq!(
            windows_path(Path::new("/home/a b/x.rbxl")),
            "Z:\\home\\a b\\x.rbxl"
        );
    }

    #[test]
    fn the_users_own_variables_win() {
        let mut c = Config::default();
        c.env.insert("WINEDEBUG".into(), "-all".into());
        let wine = Wine::new("/w".into(), "/p".into(), &c);
        let cmd = wine.command(["x"]);
        let v = cmd
            .get_envs()
            .find(|(k, _)| *k == "WINEDEBUG")
            .unwrap()
            .1
            .unwrap();
        assert_eq!(v, "-all");
    }

    #[test]
    fn dxvk_is_only_requested_for_vulkan_renderers() {
        let get = |renderer| {
            let c = Config {
                renderer,
                ..Default::default()
            };
            environment(&c)
                .into_iter()
                .find(|(k, _)| k == "WINEDLLOVERRIDES")
                .unwrap()
                .1
        };
        assert!(get(Renderer::Dxvk).contains("d3d11"));
        assert!(!get(Renderer::Opengl).contains("d3d11"));
        assert!(!get(Renderer::Vulkan).contains("d3d11"));
    }
}
