//! Installing a new Studio version beside the ones already there.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use crate::event::{Event, Sink, step};
use crate::http::{self, Checksum};
use crate::remote::{self, Package, Published, Release};
use crate::store::{Build, RECORD, Store, Task, write_atomic};
use crate::wine;

const WORKERS: usize = 6;

const APP_SETTINGS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\
<Settings>\r\n\
\t<ContentFolder>content</ContentFolder>\r\n\
\t<BaseUrl>http://www.roblox.com</BaseUrl>\r\n\
</Settings>\r\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    /// Installed. It opens the next time Studio starts.
    Ready(Release),
    /// The newest version is the one the user rolled back from.
    Held(Release),
    /// Another ReStudio is already updating.
    Busy,
}

/// Asks Roblox for the newest Studio and installs it if it is not here yet.
pub fn check(store: &Store, sink: Sink) -> Result<Outcome> {
    let Some(_lock) = store.try_lock(Task::Update)? else {
        return Ok(Outcome::Busy);
    };
    step(sink, "Checking for a new Studio");
    let latest = remote::latest()?;
    let (_, state) = store.change(|s| {
        s.checked = Some(now());
        Ok(())
    })?;
    if !state.wants(&latest) {
        return Ok(if state.held.as_ref() == Some(&latest.guid) {
            Outcome::Held(latest)
        } else {
            Outcome::UpToDate
        });
    }
    install(store, &latest, true, sink)?;
    commit(store, latest)
}

/// Studio may have been opened or rolled back while the download ran.
fn commit(store: &Store, latest: Release) -> Result<Outcome> {
    let (outcome, state) = store.change(|s| {
        if !s.wants(&latest) {
            return Ok(Outcome::Held(latest));
        }
        if s.current.is_none() {
            s.current = Some(latest.clone());
        } else {
            s.ready = Some(latest.clone());
        }
        Ok(Outcome::Ready(latest))
    })?;
    store.prune(&state)?;
    Ok(outcome)
}

/// Downloads the version in use again from scratch.
pub fn repair(store: &Store, sink: Sink) -> Result<Release> {
    let _lock = store.lock(Task::Update)?;
    let release = match store.state()?.current {
        Some(r) => r,
        None => bail!("Studio is not installed yet"),
    };
    // Its files are about to be replaced.
    if wine::studio_running(&store.paths.prefix()) {
        bail!("close Studio before downloading it again");
    }
    install(store, &release, false, sink)?;
    Ok(release)
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The files from Roblox's packages that ReStudio replaces.
pub const WORDMARK: &str = "StudioContent/textures/LoginPage/RobloxStudioLockupLoginPage.png";
pub const BACKGROUND: &str = "StudioContent/textures/LoginPage/Background.png";

/// Installs one version. `reuse` shares unchanged packages with installed ones.
pub fn install(store: &Store, release: &Release, reuse: bool, sink: Sink) -> Result<()> {
    step(sink, "Reading the package list");
    let published = Published::find(&release.guid)?;
    let folders = published.folders()?;
    let fetch = |p: &Package, dest: &Path| {
        http::download(
            http::agent(),
            &published.url(&p.name),
            dest,
            &Checksum::Md5(&p.md5),
            &|bytes| {
                sink(Event::Received {
                    md5: p.md5.clone(),
                    bytes,
                })
            },
        )
    };
    assemble(
        store,
        release,
        &published.packages,
        &folders,
        reuse,
        &fetch,
        sink,
    )
}

type Fetch<'a> = &'a (dyn Fn(&Package, &Path) -> Result<()> + Sync);

/// Builds a complete version in a staging folder, then renames it into place.
fn assemble(
    store: &Store,
    release: &Release,
    packages: &[Package],
    folders: &BTreeMap<String, String>,
    reuse: bool,
    fetch: Fetch,
    sink: Sink,
) -> Result<()> {
    let existing = if reuse { store.builds() } else { Vec::new() };
    let mut jobs = Vec::with_capacity(packages.len());
    for package in packages {
        let folder = folders.get(&package.name).with_context(|| {
            format!(
                "Roblox added a package this ReStudio does not know: {}",
                package.name
            )
        })?;
        let folder = safe_path(folder)
            .with_context(|| format!("{} asks for a folder outside Studio", package.name))?;
        let source = existing
            .iter()
            .find(|b| provides(store, b, &package.md5, &folder));
        jobs.push((package, folder, source));
    }
    sink(Event::Plan {
        version: release.version.clone(),
        packages: jobs
            .iter()
            .map(|(p, _, s)| ((*p).clone(), s.is_none()))
            .collect(),
    });

    fs::create_dir_all(store.paths.builds())?;
    let needed: u64 = jobs
        .iter()
        .filter(|j| j.2.is_none())
        .map(|j| j.0.download + j.0.unpacked)
        .sum();
    let free = free_space(&store.paths.builds())?;
    if free < needed {
        bail!(
            "not enough disk space: this update needs {} MB and {} MB is free",
            needed / 1_000_000,
            free / 1_000_000
        );
    }

    let staging = store.paths.builds().join(".staging");
    remove_dir(&staging)?;
    fs::create_dir_all(&staging)?;

    step(sink, format!("Installing {}", release.version));
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let done = Mutex::new(BTreeMap::new());
    let first_error = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(jobs.len()) {
            scope.spawn(|| {
                while !failed.load(Ordering::Relaxed) {
                    let Some((package, folder, source)) =
                        jobs.get(next.fetch_add(1, Ordering::Relaxed))
                    else {
                        return;
                    };
                    let placed = match source {
                        Some(build) => link(store, build, &package.md5, &staging),
                        None => unpack(store, package, folder, fetch, &staging),
                    };
                    match placed {
                        Ok(files) => {
                            done.lock().unwrap().insert(package.md5.clone(), files);
                            sink(Event::Placed {
                                md5: package.md5.clone(),
                            });
                        }
                        Err(e) => {
                            failed.store(true, Ordering::Relaxed);
                            let e = e.context(format!("could not install {}", package.name));
                            first_error.lock().unwrap().get_or_insert(e);
                        }
                    }
                }
            });
        }
    });
    if let Some(e) = first_error.into_inner().unwrap() {
        // Finished downloads stay in the cache for the next attempt.
        remove_dir(&staging)?;
        return Err(e);
    }

    fs::write(staging.join("AppSettings.xml"), APP_SETTINGS)?;
    let build = Build {
        release: release.clone(),
        packages: done.into_inner().unwrap(),
        contents: packages.to_vec(),
        fetched: jobs
            .iter()
            .filter(|j| j.2.is_none())
            .map(|j| j.0.md5.clone())
            .collect(),
    };
    write_atomic(&staging.join(RECORD), &serde_json::to_vec(&build)?)?;

    let target = store.paths.build(&release.guid);
    let old = store.paths.builds().join(".old");
    remove_dir(&old)?;
    if target.exists() {
        fs::rename(&target, &old)?;
    }
    fs::rename(&staging, &target)?;
    remove_dir(&old)?;
    remove_dir(&store.paths.downloads())?;
    Ok(())
}

/// Whether `build` still holds every file of this package, in this folder.
fn provides(store: &Store, build: &Build, md5: &str, folder: &Path) -> bool {
    let root = store.paths.build(&build.release.guid);
    build.packages.get(md5).is_some_and(|files| {
        files.iter().all(|(name, size)| {
            Path::new(name).starts_with(folder)
                && fs::metadata(root.join(name)).is_ok_and(|m| {
                    m.is_file()
                        && (m.len() == *size || [WORDMARK, BACKGROUND].contains(&name.as_str()))
                })
        })
    })
}

fn link(store: &Store, build: &Build, md5: &str, staging: &Path) -> Result<Vec<(String, u64)>> {
    let root = store.paths.build(&build.release.guid);
    let files = build.packages[md5].clone();
    for (name, _) in &files {
        let to = staging.join(name);
        fs::create_dir_all(to.parent().context("file has no folder")?)?;
        clone_file(&root.join(name), &to)?;
    }
    Ok(files)
}

/// Shares the data where the filesystem can, so versions cost little disk space.
fn clone_file(from: &Path, to: &Path) -> io::Result<()> {
    {
        let src = File::open(from)?;
        let dst = File::create(to)?;
        // SAFETY: both descriptors are open for the whole call.
        if unsafe { libc::ioctl(dst.as_raw_fd(), libc::FICLONE as _, src.as_raw_fd()) } == 0 {
            return Ok(());
        }
    }
    fs::remove_file(to)?;
    fs::hard_link(from, to).or_else(|_| fs::copy(from, to).map(drop))
}

fn unpack(
    store: &Store,
    package: &Package,
    folder: &Path,
    fetch: Fetch,
    staging: &Path,
) -> Result<Vec<(String, u64)>> {
    let archive = store.paths.downloads().join(&package.md5);
    if !archive.exists() || !http::file_matches(&archive, &Checksum::Md5(&package.md5))? {
        fetch(package, &archive)?;
    }
    let mut files = Vec::new();
    let mut place = |relative: PathBuf, from: &mut dyn io::Read| -> Result<()> {
        let to = staging.join(&relative);
        fs::create_dir_all(to.parent().context("file has no folder")?)?;
        let size = io::copy(from, &mut File::create(&to)?)?;
        let name = relative.to_str().context("file name is not text")?;
        files.push((name.to_owned(), size));
        Ok(())
    };
    if !package.name.ends_with(".zip") {
        place(folder.join(&package.name), &mut File::open(&archive)?)?;
        return Ok(files);
    }
    let mut zip = zip::ZipArchive::new(File::open(&archive)?)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name().to_owned();
        let relative = safe_path(&name)
            .with_context(|| format!("the archive holds an unsafe file name: {name:?}"))?;
        if name.ends_with(['/', '\\']) || relative.as_os_str().is_empty() {
            fs::create_dir_all(staging.join(folder).join(relative))?;
            continue;
        }
        place(folder.join(relative), &mut entry)?;
    }
    Ok(files)
}

/// Turns a Windows-style relative path into a local one that cannot leave its
/// folder. `None` if it tries to. Roblox starts some names with a separator, so
/// those count as relative.
fn safe_path(path: &str) -> Option<PathBuf> {
    if path.contains([':', '\0']) {
        return None;
    }
    let mut out = PathBuf::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return None,
            part => out.push(part),
        }
    }
    Some(out)
}

fn remove_dir(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn free_space(path: &Path) -> Result<u64> {
    let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())?;
    // SAFETY: `c` is NUL-terminated and `stat` is a valid destination.
    unsafe {
        let mut stat: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut stat) != 0 {
            return Err(io::Error::last_os_error()).context("could not read free disk space");
        }
        Ok(stat.f_bavail as u64 * stat.f_frsize as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Paths;
    use crate::store::State;
    use md5::{Digest, Md5};
    use std::io::Write;

    struct Fixture {
        _dir: tempfile::TempDir,
        store: Store,
        archives: BTreeMap<String, Vec<u8>>,
        folders: BTreeMap<String, String>,
        fetched: Mutex<Vec<String>>,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Store::new(Paths::under(dir.path()));
            let folders = [
                ("App.zip", ""),
                ("Sky.zip", "content\\sky\\"),
                ("Lib.zip", ".\\"),
            ]
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .into();
            Self {
                _dir: dir,
                store,
                archives: BTreeMap::new(),
                folders,
                fetched: Mutex::default(),
            }
        }

        fn package(&mut self, name: &str, files: &[(&str, &str)]) -> Package {
            let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
            for (file, body) in files {
                zip.start_file(*file, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            }
            let bytes = zip.finish().unwrap().into_inner();
            let md5: String = Md5::digest(&bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            let p = Package {
                name: name.into(),
                md5: md5.clone(),
                download: bytes.len() as u64,
                unpacked: 1,
            };
            self.archives.insert(md5, bytes);
            p
        }

        fn install(&self, n: u32, packages: &[Package], fail_on: Option<&str>) -> Result<Release> {
            let release = Release {
                version: format!("0.{n}"),
                guid: format!("version-{n}"),
            };
            let fetch = |p: &Package, dest: &Path| {
                if fail_on == Some(p.name.as_str()) {
                    bail!("connection lost");
                }
                self.fetched.lock().unwrap().push(p.name.clone());
                fs::create_dir_all(dest.parent().unwrap())?;
                Ok(fs::write(dest, &self.archives[&p.md5])?)
            };
            assemble(
                &self.store,
                &release,
                packages,
                &self.folders,
                true,
                &fetch,
                &|_| {},
            )?;
            Ok(release)
        }

        fn read(&self, r: &Release, file: &str) -> String {
            fs::read_to_string(self.store.paths.build(&r.guid).join(file)).unwrap()
        }

        fn take_fetched(&self) -> Vec<String> {
            let mut v = std::mem::take(&mut *self.fetched.lock().unwrap());
            v.sort();
            v
        }
    }

    #[test]
    fn unpacks_windows_paths_into_the_right_folders() {
        let mut f = Fixture::new();
        let p = [
            f.package("App.zip", &[("Studio.exe", "one"), ("Qml\\Main.qml", "q")]),
            f.package("Sky.zip", &[("sun.png", "sun")]),
        ];
        let r = f.install(1, &p, None).unwrap();
        assert_eq!(f.read(&r, "Studio.exe"), "one");
        assert_eq!(f.read(&r, "Qml/Main.qml"), "q");
        assert_eq!(f.read(&r, "content/sky/sun.png"), "sun");
        assert!(
            f.read(&r, "AppSettings.xml")
                .contains("<ContentFolder>content")
        );
    }

    /// Vinegar forgets the packages it kept, so its third update fetches them again.
    #[test]
    fn unchanged_packages_are_never_fetched_twice_across_many_updates() {
        let mut f = Fixture::new();
        let sky = f.package("Sky.zip", &[("sun.png", "sun")]);
        for n in 1..=4 {
            let app = f.package("App.zip", &[("Studio.exe", &format!("build {n}"))]);
            let r = f.install(n, &[app, sky.clone()], None).unwrap();
            let expected: &[&str] = if n == 1 {
                &["App.zip", "Sky.zip"]
            } else {
                &["App.zip"]
            };
            assert_eq!(f.take_fetched(), expected, "update {n}");
            assert_eq!(f.read(&r, "content/sky/sun.png"), "sun");
            assert_eq!(f.read(&r, "Studio.exe"), format!("build {n}"));
        }
    }

    #[test]
    fn files_dropped_from_a_package_do_not_linger() {
        let mut f = Fixture::new();
        let a = f.package("App.zip", &[("Studio.exe", "1"), ("old.dll", "x")]);
        f.install(1, &[a], None).unwrap();
        let b = f.package("App.zip", &[("Studio.exe", "2")]);
        let r = f.install(2, &[b], None).unwrap();
        assert!(!f.store.paths.build(&r.guid).join("old.dll").exists());
    }

    #[test]
    fn an_interrupted_update_leaves_the_installed_version_alone_and_resumes() {
        let mut f = Fixture::new();
        let app = f.package("App.zip", &[("Studio.exe", "1")]);
        let r1 = f.install(1, &[app], None).unwrap();
        f.take_fetched();

        let app = f.package("App.zip", &[("Studio.exe", "2")]);
        // Verified by a previous attempt that then lost its connection.
        fs::create_dir_all(f.store.paths.downloads()).unwrap();
        fs::write(
            f.store.paths.downloads().join(&app.md5),
            &f.archives[&app.md5],
        )
        .unwrap();
        let sky = f.package("Sky.zip", &[("sun.png", "sun")]);
        let p = [app, sky];
        assert!(f.install(2, &p, Some("Sky.zip")).is_err());
        assert_eq!(f.read(&r1, "Studio.exe"), "1");
        assert!(f.store.build("version-2").is_none());

        f.take_fetched();
        let r2 = f.install(2, &p, None).unwrap();
        assert_eq!(f.take_fetched(), ["Sky.zip"]);
        assert_eq!(f.read(&r2, "Studio.exe"), "2");
        assert_eq!(f.read(&r1, "Studio.exe"), "1");
    }

    #[test]
    fn a_damaged_file_is_fetched_again_instead_of_reused() {
        let mut f = Fixture::new();
        let app = f.package("App.zip", &[("Studio.exe", "whole")]);
        let r = f.install(1, std::slice::from_ref(&app), None).unwrap();
        fs::write(f.store.paths.build(&r.guid).join("Studio.exe"), "cut").unwrap();
        f.take_fetched();
        let r2 = f.install(2, &[app], None).unwrap();
        assert_eq!(f.take_fetched(), ["App.zip"]);
        assert_eq!(f.read(&r2, "Studio.exe"), "whole");
    }

    #[test]
    fn an_archive_cannot_write_outside_its_folder() {
        for bad in ["..\\..\\evil", "/../evil", "C:\\evil", "a/../../evil"] {
            let mut f = Fixture::new();
            let p = f.package("App.zip", &[(bad, "x")]);
            assert!(f.install(1, &[p], None).is_err(), "{bad}");
        }
        let mut f = Fixture::new();
        f.folders.insert("App.zip".into(), "..\\".into());
        let p = f.package("App.zip", &[("a", "x")]);
        assert!(f.install(1, &[p], None).is_err());
    }

    #[test]
    fn names_that_start_with_a_separator_stay_inside_the_version() {
        let mut f = Fixture::new();
        let p = f.package(
            "Sky.zip",
            &[("\\", ""), ("\\sun.png", "sun"), ("/moon.png", "moon")],
        );
        let r = f.install(1, &[p], None).unwrap();
        assert_eq!(f.read(&r, "content/sky/sun.png"), "sun");
        assert_eq!(f.read(&r, "content/sky/moon.png"), "moon");
    }

    #[test]
    fn pruning_an_old_version_does_not_damage_the_one_that_shares_its_files() {
        let mut f = Fixture::new();
        let sky = f.package("Sky.zip", &[("sun.png", "sun")]);
        f.install(1, std::slice::from_ref(&sky), None).unwrap();
        let r2 = f.install(2, &[sky], None).unwrap();
        f.store
            .prune(&State {
                current: Some(r2.clone()),
                ..Default::default()
            })
            .unwrap();
        assert!(!f.store.paths.build("version-1").exists());
        assert_eq!(f.read(&r2, "content/sky/sun.png"), "sun");
    }

    #[test]
    fn opening_studio_during_a_download_is_not_undone_when_it_finishes() {
        let mut f = Fixture::new();
        let p = f.package("App.zip", &[("Studio.exe", "x")]);
        let r = [1, 2, 3].map(|n| f.install(n, std::slice::from_ref(&p), None).unwrap());
        f.store
            .change(|s| {
                (s.current, s.ready) = (Some(r[0].clone()), Some(r[1].clone()));
                Ok(())
            })
            .unwrap();
        let _downloading = f.store.lock(Task::Update).unwrap();
        // Studio opens meanwhile, without waiting, and moves to version 2.
        f.store.change(|s| Ok(s.promote())).unwrap();
        commit(&f.store, r[2].clone()).unwrap();
        let s = f.store.state().unwrap();
        assert_eq!(
            (s.current, s.previous, s.ready),
            (Some(r[1].clone()), Some(r[0].clone()), Some(r[2].clone()))
        );
    }

    #[test]
    fn rolling_back_during_a_download_wins() {
        let mut f = Fixture::new();
        let p = f.package("App.zip", &[("Studio.exe", "x")]);
        let r = [1, 2].map(|n| f.install(n, std::slice::from_ref(&p), None).unwrap());
        f.store
            .change(|s| {
                (s.current, s.held) = (Some(r[0].clone()), Some(r[1].guid.clone()));
                Ok(())
            })
            .unwrap();
        assert_eq!(
            commit(&f.store, r[1].clone()).unwrap(),
            Outcome::Held(r[1].clone())
        );
        assert_eq!(f.store.state().unwrap().ready, None);
    }
}
