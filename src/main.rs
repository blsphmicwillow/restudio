use std::process::ExitCode;

use anyhow::{Result, bail};
use restudio::config::Config;
use restudio::event::Event;
use restudio::paths::Paths;
use restudio::store::{Store, Task};
use restudio::update::{self, Outcome};
use restudio::{desktop, runtime, wine};

#[cfg(feature = "gui")]
mod ui;

const HELP: &str = "\
ReStudio opens Roblox Studio on Linux and keeps it current.

  restudio [FILE|LINK]         Open Studio
  restudio settings            Graphics, updates and versions
  restudio log                 Show Studio's log
  restudio update              Install the newest Studio beside the current one
  restudio status              Show installed versions
  restudio rollback            Return to the previous version
  restudio repair              Download the current version again
  restudio setup               Add ReStudio to the menu and handle Studio links
  restudio background on|off   Look for updates every ten minutes
";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("restudio: {e:#}");
            ExitCode::FAILURE
        }
    }
}

pub enum View {
    /// Opens Studio with these arguments.
    Opening(Vec<String>),
    Settings,
    Log,
}

fn run(args: Vec<String>) -> Result<ExitCode> {
    let store = Store::new(Paths::from_env());
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        [] => return open(store, Vec::new()),
        ["settings"] => return window(store, View::Settings),
        ["log"] => return window(store, View::Log),
        // Started by ReStudio itself.
        ["watch"] => {
            // Ends with this process. Studio works the same without it.
            #[cfg(feature = "gui")]
            for (what, run) in [
                ("purple button", ui::button::run as fn() -> Result<()>),
                ("ReStudio menu", ui::menu::run),
            ] {
                std::thread::spawn(move || {
                    if let Err(e) = run() {
                        eprintln!("restudio: Studio goes without the {what}: {e:#}");
                    }
                });
            }
            runtime::watch(&store)?;
        }
        ["open", rest @ ..] => {
            return open(store, rest.iter().map(|s| s.to_string()).collect());
        }
        ["update"] => {
            let outcome = update::check(&store, &print)?;
            println!("{}", describe(&outcome));
            // Keeps Wine fresh here so that opening Studio never waits for it.
            if outcome != Outcome::Busy
                && let Some(_lock) = store.try_lock(Task::Launch)?
            {
                let config = Config::load(&store.paths)?;
                if let Err(e) = runtime::update_wine(&store, &config, &print) {
                    eprintln!("Wine was not refreshed: {e:#}");
                }
            }
        }
        ["status"] => {
            let s = store.state()?;
            for (label, r) in [
                ("Current", s.current),
                ("Previous", s.previous),
                ("Ready", s.ready),
            ] {
                println!(
                    "{label:<9} {}",
                    r.map_or("none".into(), |r| format!("{} ({})", r.version, r.guid))
                );
            }
        }
        ["rollback"] => {
            let (_, s) = store.change(|s| s.roll_back())?;
            println!(
                "Studio {} opens next.",
                s.current.expect("rolled back").version
            );
        }
        ["repair"] => println!(
            "Studio {} was downloaded again.",
            update::repair(&store, &print)?.version
        ),
        ["setup"] => desktop::integrate()?,
        ["background", "on"] => desktop::set_background(true)?,
        ["background", "off"] => desktop::set_background(false)?,
        ["help" | "--help" | "-h"] => print!("{HELP}"),
        ["--version" | "-V"] => println!("restudio {}", env!("CARGO_PKG_VERSION")),
        // The menu entry passes a link or a file, or nothing.
        [one] if one.starts_with("roblox-studio") || std::path::Path::new(one).is_file() => {
            return open(store, args);
        }
        _ => bail!("unknown command\n\n{HELP}"),
    }
    Ok(ExitCode::SUCCESS)
}

fn open(store: Store, args: Vec<String>) -> Result<ExitCode> {
    let has_display = ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some());
    let running = wine::studio_running(&store.paths.prefix());
    // A link or file for a Studio that is already open goes straight to it.
    if cfg!(feature = "gui") && has_display && !running {
        return window(store, View::Opening(args));
    }
    let config = Config::load(&store.paths)?;
    let status = runtime::open(&store, &config, &args, &print, &|| {
        if let Err(e) = runtime::start_watching() {
            eprintln!("restudio: updates wait until the next start: {e:#}");
        }
    })?;
    Ok(if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(feature = "gui")]
fn window(store: Store, view: View) -> Result<ExitCode> {
    ui::run(store, view)?;
    Ok(ExitCode::SUCCESS)
}

#[cfg(not(feature = "gui"))]
fn window(_: Store, _: View) -> Result<ExitCode> {
    print!("{HELP}");
    Ok(ExitCode::SUCCESS)
}

fn describe(outcome: &Outcome) -> String {
    match outcome {
        Outcome::UpToDate => "Studio is up to date.".into(),
        Outcome::Ready(r) => format!("Studio {} is installed and opens next.", r.version),
        Outcome::Held(r) => format!("Studio {} is out, but you rolled back from it.", r.version),
        Outcome::Busy => "Another ReStudio is already updating.".into(),
    }
}

fn print(event: Event) {
    match event {
        Event::Step(text) => println!("{text}"),
        Event::Plan { packages, .. } => {
            let changed = packages.iter().filter(|p| p.1);
            let bytes: u64 = changed.clone().map(|p| p.0.download).sum();
            println!(
                "{} of {} packages changed, {} MB to download",
                changed.count(),
                packages.len(),
                bytes / 1_000_000
            );
        }
        Event::Received { .. } | Event::Placed { .. } => {}
    }
}
