//! Talks to Roblox's servers and downloads about 1 GB:
//! `cargo test --no-default-features --test live -- --ignored`

use std::fs;
use std::sync::Mutex;

use restudio::event::Event;
use restudio::paths::Paths;
use restudio::remote::Release;
use restudio::store::Store;
use restudio::update::{self, Outcome};

#[test]
#[ignore = "downloads about 1 GB"]
fn an_older_studio_becomes_the_newest_without_fetching_everything() {
    let dir = tempfile::tempdir().unwrap();
    // Set to keep the result, for trying the window against it.
    let root = std::env::var_os("RESTUDIO_LIVE_DIR").map_or(dir.path().to_owned(), Into::into);
    let store = Store::new(Paths::under(&root));
    let old = Release {
        version: "0.1.0.0".into(),
        guid: "version-cdda02ef6a294442".into(),
    };
    update::install(&store, &old, true, &|_| {}).unwrap();
    store
        .change(|s| {
            s.current = Some(old.clone());
            Ok(())
        })
        .unwrap();
    if std::env::var_os("RESTUDIO_LIVE_DIR").is_some() {
        return;
    }

    let plan = Mutex::new(Vec::new());
    let outcome = update::check(&store, &|e| {
        if let Event::Plan { packages, .. } = e {
            *plan.lock().unwrap() = packages;
        }
    })
    .unwrap();
    let Outcome::Ready(new) = outcome else {
        panic!("{outcome:?}");
    };
    let plan = plan.into_inner().unwrap();
    let kept = plan.iter().filter(|p| !p.1).count();
    println!("{} kept, {} fetched", kept, plan.len() - kept);
    assert!(kept > 0);

    let state = store.state().unwrap();
    assert_eq!((state.current, state.ready), (Some(old), Some(new.clone())));
    for guid in ["version-cdda02ef6a294442", &new.guid] {
        let exe = fs::read(store.paths.build(guid).join("RobloxStudioBeta.exe")).unwrap();
        assert_eq!(&exe[..2], b"MZ");
    }
    assert_eq!(update::check(&store, &|_| {}).unwrap(), Outcome::UpToDate);
}
