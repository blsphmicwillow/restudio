//! Installed Studio versions and which of them is in use.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::paths::Paths;
use crate::remote::{Package, Release, valid_guid};

pub const RECORD: &str = "build.json";

/// What a build contains. Written last, so a build without it is incomplete.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Build {
    pub release: Release,
    /// Checksum of each package, and the files it provided with their sizes.
    pub packages: BTreeMap<String, Vec<(String, u64)>>,
    /// The packages in Roblox's order.
    pub contents: Vec<Package>,
    /// Checksums of the packages this version did not share with an earlier one.
    pub fetched: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The version that opens.
    pub current: Option<Release>,
    /// The version used before it.
    pub previous: Option<Release>,
    /// Installed and waiting for Studio to close.
    pub ready: Option<Release>,
    /// A version the user rolled back from. Not installed again.
    pub held: Option<String>,
    /// Unix time of the last answer from Roblox.
    pub checked: Option<u64>,
}

impl State {
    /// Moves to the waiting version, if there is one.
    pub fn promote(&mut self) -> bool {
        let Some(next) = self.ready.take() else {
            return false;
        };
        if self.current.as_ref() != Some(&next) {
            self.previous = self.current.replace(next);
        }
        true
    }

    /// Returns to the previous version and holds the one being left.
    pub fn roll_back(&mut self) -> Result<()> {
        let Some(back) = self.previous.take() else {
            bail!("there is no earlier version to return to");
        };
        // A waiting update is newer still, so that is the one Roblox offers now.
        let newest = self.ready.take();
        let left = self.current.replace(back);
        self.held = newest.or(left.clone()).map(|r| r.guid);
        self.previous = left;
        Ok(())
    }

    pub fn wants(&self, latest: &Release) -> bool {
        self.held.as_ref() != Some(&latest.guid)
            && self.newest().is_none_or(|r| r.guid != latest.guid)
    }

    fn newest(&self) -> Option<&Release> {
        self.ready.as_ref().or(self.current.as_ref())
    }

    fn uses(&self, guid: &str) -> bool {
        [&self.current, &self.previous, &self.ready]
            .into_iter()
            .flatten()
            .any(|r| r.guid == guid)
    }
}

/// Separate locks, so that a long download never keeps Studio from opening.
#[derive(Clone, Copy, Debug)]
pub enum Task {
    /// Downloading and assembling a version. Can take minutes.
    Update,
    /// Reading and changing `state.json`. Always brief.
    State,
    /// Changing Wine or its prefix, and starting Studio.
    Launch,
    /// Updating while Studio is open. One process does it.
    Watch,
}

/// Released when dropped.
pub struct Lock(#[allow(dead_code)] File);

pub struct Store {
    pub paths: Paths,
}

impl Store {
    pub fn new(paths: Paths) -> Self {
        Self { paths }
    }

    fn lock_with(&self, task: Task, extra: i32) -> Result<Option<Lock>> {
        fs::create_dir_all(&self.paths.data)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.paths.lock(&format!("{task:?}").to_lowercase()))?;
        // SAFETY: the descriptor is open for the whole call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | extra) } == 0 {
            return Ok(Some(Lock(file)));
        }
        let err = std::io::Error::last_os_error();
        if err.kind() == std::io::ErrorKind::WouldBlock {
            return Ok(None);
        }
        Err(err).context("could not lock the version store")
    }

    pub fn lock(&self, task: Task) -> Result<Lock> {
        Ok(self
            .lock_with(task, 0)?
            .expect("a blocking lock is always granted"))
    }

    /// `None` when another ReStudio is already doing this.
    pub fn try_lock(&self, task: Task) -> Result<Option<Lock>> {
        self.lock_with(task, libc::LOCK_NB)
    }

    /// Changes the state as it is now, not as it was when a long task began.
    pub fn change<T>(&self, change: impl FnOnce(&mut State) -> Result<T>) -> Result<(T, State)> {
        let _lock = self.lock(Task::State)?;
        let mut state = self.state()?;
        let value = change(&mut state)?;
        self.save(&state)?;
        Ok((value, state))
    }

    pub fn state(&self) -> Result<State> {
        let mut state: State = match fs::read(self.paths.state()) {
            Ok(b) => serde_json::from_slice(&b).context("state.json is damaged")?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(e.into()),
        };
        // A version whose files are gone must be fetched again, not opened.
        for slot in [&mut state.current, &mut state.previous, &mut state.ready] {
            if slot.as_ref().is_some_and(|r| self.build(&r.guid).is_none()) {
                *slot = None;
            }
        }
        Ok(state)
    }

    fn save(&self, state: &State) -> Result<()> {
        write_atomic(&self.paths.state(), &serde_json::to_vec_pretty(state)?)
    }

    pub fn build(&self, guid: &str) -> Option<Build> {
        if !valid_guid(guid) {
            return None;
        }
        serde_json::from_slice(&fs::read(self.paths.build(guid).join(RECORD)).ok()?).ok()
    }

    /// Every complete build on disk.
    pub fn builds(&self) -> Vec<Build> {
        fs::read_dir(self.paths.builds())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| self.build(e.file_name().to_str()?))
            .collect()
    }

    /// Deletes builds that nothing refers to, and unfinished ones.
    pub fn prune(&self, state: &State) -> Result<()> {
        let Ok(entries) = fs::read_dir(self.paths.builds()) else {
            return Ok(());
        };
        for entry in entries.flatten() {
            if !entry.file_name().to_str().is_some_and(|n| state.uses(n)) {
                fs::remove_dir_all(entry.path())?;
            }
        }
        Ok(())
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("path has no parent")?;
    fs::create_dir_all(dir)?;
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let mut f = File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(n: u32) -> Release {
        Release {
            version: format!("0.{n}"),
            guid: format!("version-{n}"),
        }
    }

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(Paths::under(dir.path()));
        (dir, store)
    }

    fn install(store: &Store, r: &Release) {
        let build = Build {
            release: r.clone(),
            packages: BTreeMap::new(),
            contents: vec![],
            fetched: vec![],
        };
        write_atomic(
            &store.paths.build(&r.guid).join(RECORD),
            &serde_json::to_vec(&build).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn promoting_keeps_the_old_version_as_previous() {
        let mut s = State {
            current: Some(rel(1)),
            ready: Some(rel(2)),
            ..Default::default()
        };
        assert!(s.promote());
        assert_eq!(
            (s.current.clone(), s.previous.clone(), s.ready.clone()),
            (Some(rel(2)), Some(rel(1)), None)
        );
        assert!(!s.promote());
        assert_eq!(s.previous, Some(rel(1)));
    }

    #[test]
    fn a_rolled_back_version_is_not_wanted_but_the_next_one_is() {
        let mut s = State {
            current: Some(rel(2)),
            previous: Some(rel(1)),
            ..Default::default()
        };
        s.roll_back().unwrap();
        assert_eq!(s.current, Some(rel(1)));
        assert_eq!(s.previous, Some(rel(2)));
        assert!(!s.wants(&rel(2)));
        assert!(s.wants(&rel(3)));
    }

    #[test]
    fn rolling_back_with_an_update_waiting_holds_the_update() {
        let mut s = State {
            current: Some(rel(2)),
            previous: Some(rel(1)),
            ready: Some(rel(3)),
            ..Default::default()
        };
        s.roll_back().unwrap();
        assert_eq!((s.current.clone(), s.ready.clone()), (Some(rel(1)), None));
        assert!(!s.wants(&rel(3)));
    }

    #[test]
    fn rolling_back_without_a_previous_version_changes_nothing() {
        let mut s = State {
            current: Some(rel(1)),
            ..Default::default()
        };
        let before = s.clone();
        assert!(s.roll_back().is_err());
        assert_eq!(s, before);
    }

    #[test]
    fn a_version_whose_files_are_missing_is_forgotten() {
        let (_d, store) = store();
        install(&store, &rel(1));
        store
            .save(&State {
                current: Some(rel(1)),
                ready: Some(rel(2)),
                ..Default::default()
            })
            .unwrap();
        let s = store.state().unwrap();
        assert_eq!((s.current, s.ready), (Some(rel(1)), None));
    }

    #[test]
    fn pruning_keeps_versions_in_use() {
        let (_d, store) = store();
        (1..=4).for_each(|n| install(&store, &rel(n)));
        fs::create_dir_all(store.paths.builds().join(".unfinished")).unwrap();
        let s = State {
            current: Some(rel(3)),
            previous: Some(rel(2)),
            ready: Some(rel(4)),
            ..Default::default()
        };
        store.prune(&s).unwrap();
        let mut left: Vec<_> = fs::read_dir(store.paths.builds())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, ["version-2", "version-3", "version-4"]);
    }

    #[test]
    fn only_one_holder_gets_the_lock() {
        let (_d, store) = store();
        let held = store.lock(Task::Update).unwrap();
        assert!(store.try_lock(Task::Update).unwrap().is_none());
        assert!(store.try_lock(Task::State).unwrap().is_some());
        drop(held);
        assert!(store.try_lock(Task::Update).unwrap().is_some());
    }
}
