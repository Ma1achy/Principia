//! One build directory per fixture type, shared by that type's copies and held by one test at a time
//! (`support/own_target.rs`; REQ-VAL-164, REQ-VAL-165; R-270): a copy of a type builds in its type's directory whichever
//! test or thread asks for it, so a warm run of the type rebuilds nothing; a second test of the type waits while the
//! first holds it, so no two cargo runs share it at once; and a thread already holding it takes it again at once,
//! rather than waiting for itself.
//!
//! Each test registers a negative control (R-176).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use crate::support_own_target as own_target;
use own_target::{fixture_files, Lease, FIXTURES};

/// How long the first lease is held after the second is asked for.
const HOLD: Duration = Duration::from_millis(300);

/// How long a thread taking a type it holds may take before it is judged to be waiting for itself.
const SELF_WAIT: Duration = Duration::from_secs(2);

/// A fresh pool of the test's own, named `pool`, and the files of a one-file source to copy.
fn fresh_pool(pool: &str) -> Vec<(PathBuf, Vec<u8>)> {
    assert_ne!(pool, FIXTURES, "the test must not disturb the shared pool");
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(pool);
    let _ = std::fs::remove_dir_all(&root);
    let source = root.with_extension("source");
    let _ = std::fs::remove_dir_all(&source);
    std::fs::create_dir_all(source.join("src")).unwrap();
    std::fs::write(source.join("src/lib.rs"), "pub fn g() {}\n").unwrap();
    fixture_files(&source)
}

/// Copy `a` of type `x`, made on one thread, then copy `b`, made on another thread in the lease `second` gives: both
/// must be in `x`'s one directory.
fn check_copies_share_their_type(pool: &str, second: fn(&str) -> Lease) {
    let files = fresh_pool(pool);
    let pool_name = pool.to_owned();
    let first = std::thread::spawn(move || {
        let lease = Lease::take(&pool_name, Some("x"));
        lease.copy("a", &files);
        (lease.dir().to_path_buf(), files)
    });
    let (built, files) = first.join().unwrap();
    let pool_name = pool.to_owned();
    let again = std::thread::spawn(move || {
        let lease = second(&pool_name);
        lease.copy("b", &files);
        lease.dir().to_path_buf()
    })
    .join()
    .unwrap();
    assert_eq!(
        again, built,
        "a second copy of type x built outside x's directory"
    );
}

#[test]
fn own_target_every_copy_of_a_type_builds_in_its_one_directory() {
    check_copies_share_their_type("own_target-share", |pool| Lease::take(pool, Some("x")));
}

validation::negative_control!(
    own_target_every_copy_of_a_type_builds_in_its_one_directory,
    "the second copy leased as another type, required to build in x's directory",
    expected = "a second copy of type x built outside x's directory",
    check_copies_share_their_type("own_target-share-control", |pool| Lease::take(
        pool,
        Some("y")
    ))
);

/// A lease of type `x` held on this thread while another thread takes a lease by `second`: that one must be granted
/// only once the first is dropped, in the same directory.
fn check_one_holder_at_a_time(pool: &str, second: fn(&str) -> Lease) {
    fresh_pool(pool);
    let first = Lease::take(pool, Some("x"));
    let held = first.dir().to_path_buf();
    let released = Arc::new(AtomicBool::new(false));
    let (asked, asking) = mpsc::channel();
    let pool_name = pool.to_owned();
    let seen = Arc::clone(&released);
    let waiter = std::thread::spawn(move || {
        asked.send(()).unwrap();
        let lease = second(&pool_name);
        (seen.load(Ordering::SeqCst), lease.dir().to_path_buf())
    });
    asking.recv().unwrap();
    std::thread::sleep(HOLD);
    released.store(true, Ordering::SeqCst);
    drop(first);
    let (after, dir) = waiter.join().unwrap();
    assert!(after, "two tests held a fixture type's directory at once");
    assert_eq!(
        dir, held,
        "the waiting lease of type x came to another directory"
    );
}

#[test]
fn own_target_a_type_is_held_by_one_test_at_a_time() {
    check_one_holder_at_a_time("own_target-wait", |pool| Lease::take(pool, Some("x")));
}

validation::negative_control!(
    own_target_a_type_is_held_by_one_test_at_a_time,
    "the second lease taken as a directory of no type, required to wait for the holder of x",
    expected = "two tests held a fixture type's directory at once",
    check_one_holder_at_a_time("own_target-wait-control", |pool| Lease::take(pool, None))
);

/// On a thread holding a lease of type `x`, `again` takes `x` once more: it must come at once, in the same directory,
/// not wait for the lease the thread itself holds.
fn check_holder_takes_it_again(pool: &str, again: fn(&str) -> PathBuf) {
    fresh_pool(pool);
    let (done, result) = mpsc::channel();
    let pool_name = pool.to_owned();
    std::thread::spawn(move || {
        let first = Lease::take(&pool_name, Some("x"));
        let second = again(&pool_name);
        let _ = done.send((first.dir().to_path_buf(), second));
    });
    let (first, second) = result
        .recv_timeout(SELF_WAIT)
        .expect("a thread holding type x waited for itself");
    assert_eq!(
        first, second,
        "the thread's second lease of x came to another directory"
    );
}

#[test]
fn own_target_a_thread_holding_a_type_takes_it_again_at_once() {
    check_holder_takes_it_again("own_target-again", |pool| {
        Lease::take(pool, Some("x")).dir().to_path_buf()
    });
}

validation::negative_control!(
    own_target_a_thread_holding_a_type_takes_it_again_at_once,
    "the second lease of x taken on another thread, which must wait for the first",
    expected = "a thread holding type x waited for itself",
    check_holder_takes_it_again("own_target-again-control", |pool| {
        let pool = pool.to_owned();
        std::thread::spawn(move || Lease::take(&pool, Some("x")).dir().to_path_buf())
            .join()
            .unwrap()
    })
);

/// A lease returns to the directory holding its copy; a warm run builds each fixture where it was built.
mod lease_directory {
    use crate::support_own_target as own_target;
    use std::path::Path;

    use validation::negative_control;

    use own_target::{fixture_files, Lease, FIXTURES};

    /// In a pool of this test's own, a copy of fixture type `qa_m0_33_copy` made in a lease `take` gives, then dropped;
    /// then, while a build of no fixture type holds a directory of the pool, a second lease `take` gives: it comes back to
    /// the directory holding the copy (so its build is warm).
    fn check_lease_returns(pool: &str, take: fn(&str) -> Lease) {
        assert_ne!(pool, FIXTURES, "the test must not disturb the shared pool");
        let _ = std::fs::remove_dir_all(Path::new(env!("CARGO_TARGET_TMPDIR")).join(pool));
        let source = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_m0_33")
            .join(format!("{pool}-source"));
        let _ = std::fs::remove_dir_all(&source);
        std::fs::create_dir_all(source.join("src")).unwrap();
        std::fs::write(source.join("src/lib.rs"), "pub fn g() {}\n").unwrap();
        let files = fixture_files(&source);
        let first = take(pool);
        let copy = first.copy("qa_m0_33_copy", &files);
        assert!(copy.join("src/lib.rs").exists(), "the copy was not written");
        let built = first.dir().to_path_buf();
        drop(first);
        let other = Lease::take(pool, None);
        let again = take(pool);
        assert_eq!(
            again.dir(),
            built,
            "the lease for a copy did not come back to the directory that built it"
        );
        drop(other);
    }

    #[test]
    fn a_lease_returns_to_the_directory_holding_its_copy() {
        check_lease_returns("qa_m0_33-lease", |pool| {
            Lease::take(pool, Some("qa_m0_33_copy"))
        });
    }

    negative_control!(
    a_lease_returns_to_the_directory_holding_its_copy,
    "a lease taken without naming the copy's type, required to come back to the directory holding it",
    expected = "the lease for a copy did not come back to the directory that built it",
    check_lease_returns("qa_m0_33-lease-control", |pool| Lease::take(pool, None))
);

    /// A fresh pool named `pool` and the files of a one-file source to copy into its leases.
    fn fresh_pool(pool: &str) -> Vec<(std::path::PathBuf, Vec<u8>)> {
        assert_ne!(pool, FIXTURES, "the test must not disturb the shared pool");
        let _ = std::fs::remove_dir_all(Path::new(env!("CARGO_TARGET_TMPDIR")).join(pool));
        let source = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_m0_33")
            .join(format!("{pool}-source"));
        let _ = std::fs::remove_dir_all(&source);
        std::fs::create_dir_all(source.join("src")).unwrap();
        std::fs::write(source.join("src/lib.rs"), "pub fn g() {}\n").unwrap();
        fixture_files(&source)
    }

    /// Two runs of a suite in a pool of this test's own. In the first, tests of the copies `a` and `b` of fixture type
    /// `x` each take the lease `take` gives, one after the other. In the second, a build of no fixture type holds a
    /// directory of the pool, and the tests of `a` and `b` take leases again: each lands in a directory that built `x` in
    /// the first run ("one build directory per fixture type shared by its copies, kept across runs"; "a warm second run
    /// of a fixture test rebuilds nothing for its fixture type").
    fn check_warm_run_keeps_its_directories(pool: &str, take: fn(&str) -> Lease) {
        let files = fresh_pool(pool);
        // The first run: the copies of `x`, one after the other.
        let mut built: Vec<std::path::PathBuf> = Vec::new();
        for copy in ["a", "b"] {
            let lease = take(pool);
            lease.copy(copy, &files);
            built.push(lease.dir().to_path_buf());
        }
        // The second run: a build of no fixture type starts first, then the tests of `x`'s copies.
        let other = Lease::take(pool, None);
        for _ in ["a", "b"] {
            let lease = take(pool);
            assert!(
            built.iter().any(|dir| dir == lease.dir()),
            "a warm run's lease for fixture x landed in {}, a target directory that never built it (built in \
             {built:?})",
            lease.dir().display()
        );
        }
        drop(other);
    }

    #[test]
    fn a_warm_run_builds_each_fixture_where_it_was_built() {
        check_warm_run_keeps_its_directories("qa_m0_33-warm-run", |pool| {
            Lease::take(pool, Some("x"))
        });
    }

    negative_control!(
        a_warm_run_builds_each_fixture_where_it_was_built,
        "leases taken without naming the fixture type, required to land where x was built",
        expected = "a target directory that never built it",
        check_warm_run_keeps_its_directories("qa_m0_33-warm-run-control", |pool| Lease::take(
            pool, None
        ))
    );
}

/// A fixture type's copies share one build directory, held by one process at a time.
#[cfg(unix)]
mod type_directory {
    use crate::support_own_target as own_target;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use validation::negative_control;
    use validation::spawn::Spawn;

    use own_target::{fixture_files, Lease, FIXTURES};

    /// A fresh pool of this file's own, named `pool`, and the files of a one-file source to copy into its leases.
    fn fresh_pool(pool: &str) -> Vec<(PathBuf, Vec<u8>)> {
        assert_ne!(pool, FIXTURES, "the test must not disturb the shared pool");
        let _ = std::fs::remove_dir_all(Path::new(env!("CARGO_TARGET_TMPDIR")).join(pool));
        let source = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_m0_33_type")
            .join(format!("{pool}-source"));
        let _ = std::fs::remove_dir_all(&source);
        std::fs::create_dir_all(source.join("src")).unwrap();
        std::fs::write(source.join("src/lib.rs"), "pub fn g() {}\n").unwrap();
        fixture_files(&source)
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // One build directory per fixture type, shared by its copies.

    /// Three copies of fixture type `x`, each made in the lease `take` gives for it, one after the other: all three are
    /// in one directory of the pool, and each copy's files are there.
    fn check_copies_share_one_directory(pool: &str, take: fn(&str, &str) -> Lease) {
        let files = fresh_pool(pool);
        let mut dirs: Vec<PathBuf> = Vec::new();
        for copy in ["a", "b", "c"] {
            let lease = take(pool, copy);
            let written = lease.copy(copy, &files);
            assert!(
                written.join("src/lib.rs").exists(),
                "copy {copy} was not written"
            );
            if !dirs.contains(&lease.dir().to_path_buf()) {
                dirs.push(lease.dir().to_path_buf());
            }
        }
        assert_eq!(
            dirs.len(),
            1,
            "the copies of fixture type x build in {} directories, not one: {dirs:?}",
            dirs.len()
        );
    }

    #[test]
    fn the_copies_of_a_fixture_type_share_one_build_directory() {
        check_copies_share_one_directory("qa_m0_33_type-share", |pool, _copy| {
            Lease::take(pool, Some("x"))
        });
    }

    negative_control!(
        the_copies_of_a_fixture_type_share_one_build_directory,
        "a directory per copy, as before the shared directories, required to be one directory per fixture type",
        expected = "directories, not one",
        check_copies_share_one_directory("qa_m0_33_type-share-control", |pool, copy| {
            Lease::take(pool, Some(copy))
        })
    );

    // ---------------------------------------------------------------------------------------------------------------------
    // Under nextest: a type's directory is held by one process at a time.

    /// Set in the child process: the directory the child and its parent signal through.
    const CHILD_DIR: &str = "QA_M0_33_TYPE_CHILD_DIR";
    /// Set in the child process: the pool the child leases type `x` of.
    const CHILD_POOL: &str = "QA_M0_33_TYPE_CHILD_POOL";

    /// The child's side: hold type `x` of the pool, say so in `held`, wait for `go`, write `released`, then let go.
    fn child(signals: &Path, pool: &str) {
        let lease = Lease::take(pool, Some("x"));
        std::fs::write(signals.join("held"), lease.dir().to_str().unwrap()).unwrap();
        let started = Instant::now();
        while !signals.join("go").exists() {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the parent never said go"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::write(signals.join("released"), "").unwrap();
        drop(lease);
    }

    /// Another process (this test binary, running this test as the child) holds type `x` of a pool of this test's own
    /// until told to go; meanwhile this process takes the lease `take` gives. That lease must be granted only once the
    /// child has let go, and in `x`'s directory. The child is told to go once this process's lease is granted, or after
    /// [`GIVE`], whichever comes first.
    fn check_one_process_at_a_time(test: &str, pool: &str, take: fn(&str) -> Lease) {
        /// How long a lease that waits for the child is given before the child is told to go.
        const GIVE: Duration = Duration::from_secs(2);
        if let (Ok(signals), Ok(pool)) = (std::env::var(CHILD_DIR), std::env::var(CHILD_POOL)) {
            return child(Path::new(&signals), &pool);
        }
        fresh_pool(pool);
        let signals = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_m0_33_type")
            .join(format!("{pool}-signals"));
        let _ = std::fs::remove_dir_all(&signals);
        std::fs::create_dir_all(&signals).unwrap();
        let exe = std::env::current_exe().unwrap();
        // libtest's exact name carries the module path, less the crate's own name.
        let path = module_path!().split_once("::").map_or("", |(_, rest)| rest);
        let (child_signals, child_pool, child_test) =
            (signals.clone(), pool.to_owned(), format!("{path}::{test}"));
        let child_run = std::thread::spawn(move || {
            Command::new(exe)
                .args([&child_test, "--exact", "--nocapture", "--test-threads", "1"])
                .env(CHILD_DIR, &child_signals)
                .env(CHILD_POOL, &child_pool)
                .output_within(Duration::from_secs(120))
        });
        let started = Instant::now();
        while !signals.join("held").exists() {
            assert!(
                started.elapsed() < Duration::from_secs(60) && !child_run.is_finished(),
                "the child process never held type x"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let child_dir = PathBuf::from(std::fs::read_to_string(signals.join("held")).unwrap());
        let (granted, grant) = mpsc::channel();
        let (taker_signals, taker_pool) = (signals.clone(), pool.to_owned());
        let taker = std::thread::spawn(move || {
            let lease = take(&taker_pool);
            let released = taker_signals.join("released").exists();
            let _ = granted.send(());
            (released, lease.dir().to_path_buf())
        });
        let _ = grant.recv_timeout(GIVE);
        std::fs::write(signals.join("go"), "").unwrap();
        let (released, dir) = taker.join().unwrap();
        let output = child_run
            .join()
            .unwrap()
            .expect("the child process ran within its timeout");
        assert!(
            output.status.success(),
            "the child process failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            released,
            "two processes held fixture type x's directory at once"
        );
        assert_eq!(
            dir, child_dir,
            "the lease of type x waiting on another process came to another directory"
        );
    }

    #[test]
    fn a_fixture_type_is_held_by_one_process_at_a_time() {
        check_one_process_at_a_time(
            "a_fixture_type_is_held_by_one_process_at_a_time",
            "qa_m0_33_type-process",
            |pool| Lease::take(pool, Some("x")),
        );
    }

    negative_control!(
    a_fixture_type_is_held_by_one_process_at_a_time,
    "this process's lease taken as a directory of no type, required to wait for the child holding x",
    expected = "two processes held fixture type x's directory at once",
    check_one_process_at_a_time(
        "a_fixture_type_is_held_by_one_process_at_a_time",
        "qa_m0_33_type-process-control",
        |pool| Lease::take(pool, None),
    )
);
}
