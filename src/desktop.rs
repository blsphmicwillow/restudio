//! Fitting into the desktop: menu entry, links, file types, background checks.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::NAME;
use crate::store::write_atomic;
use crate::wine::STUDIO;

pub const APP_ID: &str = "dev.restudio.ReStudio";
const ICON: &[u8] = include_bytes!("../assets/icon.svg");
const TIMER: &str = "restudio-update.timer";
const LINKS: [&str; 4] = [
    "x-scheme-handler/roblox-studio",
    "x-scheme-handler/roblox-studio-auth",
    "application/x-roblox-place",
    "application/x-roblox-model",
];

const FILE_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-roblox-place">
    <comment>Roblox place</comment>
    <glob pattern="*.rbxl"/>
    <glob pattern="*.rbxlx"/>
  </mime-type>
  <mime-type type="application/x-roblox-model">
    <comment>Roblox model</comment>
    <glob pattern="*.rbxm"/>
    <glob pattern="*.rbxmx"/>
  </mime-type>
</mime-info>
"#;

fn base(var: &str, fallback: &str) -> Result<PathBuf> {
    match env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        Some(p) => Ok(p),
        None => Ok(PathBuf::from(env::var_os("HOME").context("HOME is not set")?).join(fallback)),
    }
}

/// `StartupWMClass` gives Studio's own window our icon and name in the taskbar.
/// ReStudio's windows are known by the entry's file name.
fn entry(exe: &Path) -> String {
    let exec = quote_exec(exe);
    let class = STUDIO.to_lowercase();
    format!(
        "[Desktop Entry]\nType=Application\nName={NAME}\nGenericName=Roblox Studio\n\
         Comment=Open Roblox Studio and keep it current\nExec={} %u\nIcon={APP_ID}\n\
         Terminal=false\nCategories=Development;Game;\nActions=settings;log;\nStartupWMClass={class}\n\
         MimeType={};\n\n\
         [Desktop Action settings]\nName=ReStudio settings\nExec={exec} settings\n\n\
         [Desktop Action log]\nName=Studio log\nExec={exec} log\n",
        exec,
        LINKS.join(";")
    )
}

/// Quoting for the `Exec` key of a desktop entry.
fn quote_exec(path: &Path) -> String {
    let mut out = String::from("\"");
    for c in path.display().to_string().chars() {
        match c {
            // Escaped once for quoting, and the backslash once more as a string value.
            '"' | '`' | '$' => out.extend(["\\\\", &c.to_string()]),
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Runs [`integrate`] on the first start, and again if ReStudio has moved.
/// Signing in needs it: the browser hands the sign-in back through a link.
pub fn integrate_once() -> Result<()> {
    let file = base("XDG_DATA_HOME", ".local/share")?
        .join("applications")
        .join(format!("{APP_ID}.desktop"));
    if std::fs::read_to_string(file)
        .is_ok_and(|now| now == entry(&env::current_exe().unwrap_or_default()))
    {
        return Ok(());
    }
    integrate()
}

/// Adds ReStudio to the menu and makes it open Studio links and files.
pub fn integrate() -> Result<()> {
    let data = base("XDG_DATA_HOME", ".local/share")?;
    let exe = env::current_exe()?;
    let apps = data.join("applications");
    write_atomic(
        &apps.join(format!("{APP_ID}.desktop")),
        entry(&exe).as_bytes(),
    )?;
    write_atomic(
        &data.join(format!("icons/hicolor/scalable/apps/{APP_ID}.svg")),
        ICON,
    )?;
    // Desktops remember icons they did not find. A new date on the folder tells
    // them to look again, and KDE's taskbar has to be told directly.
    let _ = std::fs::File::open(data.join("icons/hicolor"))
        .and_then(|folder| folder.set_modified(std::time::SystemTime::now()));
    let refresh = [
        "--session",
        "--type=signal",
        "/KIconLoader",
        "org.kde.KIconLoader.iconChanged",
        "int32:0",
    ];
    let _ = quiet("dbus-send", &refresh.map(std::ffi::OsStr::new));
    let mime = data.join("mime");
    write_atomic(&mime.join("packages/restudio.xml"), FILE_TYPES.as_bytes())?;
    // These refresh caches. Desktops without them read the files directly.
    let _ = quiet("update-mime-database", &[mime.as_os_str()]);
    let _ = quiet("update-desktop-database", &[apps.as_os_str()]);
    let desktop = format!("{APP_ID}.desktop");
    let mut args = vec!["default".as_ref(), desktop.as_ref()];
    args.extend(LINKS.iter().map(std::ffi::OsStr::new));
    if !quiet("xdg-mime", &args)? {
        bail!("xdg-mime could not make ReStudio the default for Studio links");
    }
    Ok(())
}

fn quiet(program: &str, args: &[&std::ffi::OsStr]) -> Result<bool> {
    Ok(Command::new(program)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .with_context(|| format!("{program} is not installed"))?
        .success())
}

pub fn background_enabled() -> bool {
    quiet(
        "systemctl",
        &["--user", "is-enabled", TIMER].map(std::ffi::OsStr::new),
    )
    .unwrap_or(false)
}

/// Checks for updates every ten minutes through systemd, so nothing stays running.
pub fn set_background(on: bool) -> Result<()> {
    let units = base("XDG_CONFIG_HOME", ".config")?.join("systemd/user");
    if on {
        let exe = env::current_exe()?.display().to_string();
        let exe = exe
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$");
        write_atomic(
            &units.join("restudio-update.service"),
            format!(
                "[Unit]\nDescription=Fetch the newest Roblox Studio\n\n\
                 [Service]\nType=oneshot\nExecStart=\"{exe}\" update\n\
                 Nice=10\nIOSchedulingClass=idle\n"
            )
            .as_bytes(),
        )?;
        write_atomic(
            &units.join(TIMER),
            b"[Unit]\nDescription=Look for a new Roblox Studio\n\n\
              [Timer]\nOnStartupSec=2min\nOnUnitInactiveSec=10min\nRandomizedDelaySec=1min\n\n\
              [Install]\nWantedBy=timers.target\n",
        )?;
    }
    let run = |args: &[&str]| {
        let args: Vec<_> = ["--user"]
            .iter()
            .chain(args)
            .map(std::ffi::OsStr::new)
            .collect();
        quiet("systemctl", &args)
    };
    run(&["daemon-reload"])?;
    if !run(&[if on { "enable" } else { "disable" }, "--now", TIMER])? {
        bail!("systemd did not accept the update timer");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_entry_survives_awkward_paths() {
        let e = entry(Path::new("/opt/my apps/100%/restudio"));
        assert!(e.contains("Exec=\"/opt/my apps/100%%/restudio\" %u\n"));
        assert!(e.contains("x-scheme-handler/roblox-studio-auth;"));
        assert_eq!(quote_exec(Path::new("/a$b")), "\"/a\\\\$b\"");
    }
}
