use super::{
    cache::{Catalog, Format, Kind, Spec},
    cleaner::clean,
    logging::{number, size},
    safety,
    scanner::{Progress, scan},
};
use std::{
    fs,
    os::windows::fs::{OpenOptionsExt, symlink_dir, symlink_file},
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};

fn make() -> (TempDir, Spec) {
    let dir = tempdir().unwrap();
    let root = dir.path().join(r"Local\NVIDIA\DXCache");
    fs::create_dir_all(&root).unwrap();
    (
        dir,
        Spec {
            name: "Test".into(),
            kind: Kind::Verified(Format::Nvidia),
            path: root,
        },
    )
}
fn put(root: &Path, file: &str, len: usize) -> PathBuf {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, vec![42; len]).unwrap();
    path
}
#[test]
fn rejects_broad_and_ambiguous_paths() {
    for p in [
        r"C:\",
        r"C:\Windows",
        r"C:\Windows\System32\ShaderCache",
        r"C:\Users",
        r"C:\Users\Name",
        r"C:\Games\Game",
        r"C:\Games\Game\..\Cache",
        r"\\server\share\Cache",
        r"\\?\C:\Games\Name\Cache",
        r"..\ShaderCache",
        r"C:\x\y\a:Cache",
        r"C:\x\y\NUL.cache",
        r"C:\x\y.\Cache",
    ] {
        assert!(safety::validate(Path::new(p), true).is_err(), "{p}");
    }
    let (_tmp, s) = make();
    assert!(safety::validate(&s.path, true).is_ok());
    assert!(safety::validate(s.path.parent().unwrap(), true).is_err());
    for key in ["USERPROFILE", "LOCALAPPDATA", "WINDIR"] {
        assert!(safety::validate(Path::new(&std::env::var_os(key).unwrap()), false).is_err());
    }
}
#[test]
fn sizes_and_formatting() {
    assert_eq!(size(0), "0 B");
    assert_eq!(size(1536), "1.50 KiB");
    assert_eq!(size(1 << 34), "16.00 GiB");
    assert_eq!(number(12345678), "12,345,678");
}
#[test]
fn overlapping_roots_count_once() {
    let (tmp, s) = make();
    let nested = s.path.join("aaaaaaaaaaaaaaaa");
    put(&nested, "5555555555555555.nvph", 9000);
    let mut sub = s.clone();
    sub.path = nested;
    let rows = scan(
        &Catalog::isolated(&tmp),
        vec![s.clone(), s, sub],
        &Progress::default(),
        true,
    );
    assert_eq!(rows.logical(), 9000);
    assert_eq!(rows.files(), 1);
    assert_eq!(rows.rows.iter().filter(|r| r.ready()).count(), 1);
    assert!(!safety::overlaps(
        Path::new(r"C:\ShaderCache"),
        Path::new(r"C:\ShaderCache2")
    ));
}
#[test]
fn only_selected_scanned_files_are_deleted() {
    let (tmp, s) = make();
    let s2 = Spec {
        path: tmp.path().join(r"LocalLow\NVIDIA\DXCache"),
        ..s.clone()
    };
    let other = put(&s2.path, "2222222222222222.nvph", 125);
    let target = put(&s.path, r"123456789abcdef0\0000000000000001.nvph", 8192);
    let ignored = [
        "save.sav",
        "config.json",
        "other.bin",
        "driver.dll",
        "game.exe",
        r"Saves\shader.bin",
        "profile.cache",
        "notes.txt",
    ]
    .map(|name| put(&s.path, name, 8));
    let p = Progress::default();
    let result = scan(&Catalog::isolated(&tmp), vec![s.clone(), s2], &p, true);
    assert_eq!(result.logical(), 8192 + 125);
    let r = clean(&Catalog::isolated(&tmp), &result.rows[..1], &p);
    assert_eq!(
        (r.deleted, r.logical, r.failed),
        (1, 8192, 0),
        "{:?}",
        r.log
    );
    assert!(other.exists() && s.path.is_dir() && !target.exists());
    assert!(ignored.iter().all(|p| p.exists()));
    assert_eq!(
        scan(&Catalog::isolated(&tmp), vec![s], &p, true).logical(),
        0
    );
}
#[test]
fn changed_and_new_files_are_preserved() {
    let (tmp, s) = make();
    let changed = put(&s.path, "0000000000000001.nvph", 1);
    let p = Progress::default();
    let rows = scan(&Catalog::isolated(&tmp), vec![s.clone()], &p, true).rows;
    fs::write(&changed, b"new data").unwrap();
    let new = put(&s.path, "0000000000000002.nvph", 10);
    let r = clean(&Catalog::isolated(&tmp), &rows, &p);
    assert_eq!((r.deleted, r.skipped), (0, 1));
    assert!(changed.exists() && new.exists());
}
#[test]
fn replaced_root_is_rejected() {
    let (tmp, s) = make();
    put(&s.path, "0000000000000001.nvph", 1);
    let p = Progress::default();
    let rows = scan(&Catalog::isolated(&tmp), vec![s.clone()], &p, true).rows;
    fs::rename(&s.path, tmp.path().join("old")).unwrap();
    let new = put(&s.path, "0000000000000001.nvph", 1);
    assert_eq!(clean(&Catalog::isolated(&tmp), &rows, &p).deleted, 0);
    assert!(new.exists());
}
#[test]
fn locked_and_readonly_files_do_not_interrupt_cleanup() {
    let (tmp, s) = make();
    let locked = put(&s.path, "0000000000000003.nvph", 64);
    let readonly = put(&s.path, "0000000000000004.nvph", 20);
    let free = put(&s.path, "0000000000000005.nvph", 64);
    let mut perms = fs::metadata(&readonly).unwrap().permissions();
    let original = perms.clone();
    perms.set_readonly(true);
    fs::set_permissions(&readonly, perms).unwrap();
    let p = Progress::default();
    let rows = scan(&Catalog::isolated(&tmp), vec![s], &p, true).rows;
    let _guard = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&locked)
        .unwrap();
    let r = clean(&Catalog::isolated(&tmp), &rows, &p);
    fs::set_permissions(&readonly, original).unwrap();
    assert!(locked.is_file() && readonly.is_file() && !free.exists());
    assert_eq!((r.deleted, r.skipped, r.failed), (1, 1, 1), "{:?}", r.log);
}
#[test]
fn pre_cancelled_scans_and_cleanups_never_mutate() {
    let (tmp, s) = make();
    let file = put(&s.path, "0000000000000006.nvph", 1);
    let p = Progress::default();
    let rows = scan(&Catalog::isolated(&tmp), vec![s.clone()], &p, true).rows;
    p.cancel();
    assert!(
        scan(&Catalog::isolated(&tmp), vec![s], &p, true)
            .rows
            .is_empty()
    );
    let r = clean(&Catalog::isolated(&tmp), &rows, &p);
    assert!(r.cancelled && r.deleted == 0 && file.exists());
}
#[test]
fn junctions_hardlinks_and_reparse_ancestors_are_blocked() {
    let (tmp, s) = make();
    let outside = tmp.path().join("outside");
    let original = put(&outside, "0000000000000010.nvph", 100);
    let junction = s.path.join("junction");
    junction::create(&outside, &junction).unwrap();
    assert!(safety::pin(&junction).is_err());
    fs::create_dir_all(outside.join("Shaders")).unwrap();
    assert!(safety::validate(&junction.join("Shaders"), true).is_err());
    fs::hard_link(&original, s.path.join("0000000000000007.nvph")).unwrap();
    put(&s.path, "0000000000000008.nvph", 50);
    let p = Progress::default();
    let result = scan(&Catalog::isolated(&tmp), vec![s], &p, true);
    assert_eq!(result.logical(), 50);
    assert_eq!(result.rows[0].folder_issues, 1);
    assert_eq!(clean(&Catalog::isolated(&tmp), &result.rows, &p).deleted, 1);
    assert!(original.is_file() && junction.is_dir());
    junction::delete(&junction).unwrap();
}
#[test]
fn symlinks_are_excluded_when_permitted() {
    let (tmp, s) = make();
    let outside = tmp.path().join("outside");
    let original = put(&outside, "0000000000000010.nvph", 100);
    if let Err(e) = symlink_dir(&outside, s.path.join("link")) {
        if e.raw_os_error() == Some(1314) {
            eprintln!("SKIP symlink creation privilege unavailable");
            return;
        }
        panic!("{e}");
    }
    symlink_file(&original, s.path.join("0000000000000011.nvph")).unwrap();
    put(&s.path, "0000000000000009.nvph", 30);
    let p = Progress::default();
    let result = scan(&Catalog::isolated(&tmp), vec![s], &p, true);
    assert_eq!(result.logical(), 30);
    assert_eq!(clean(&Catalog::isolated(&tmp), &result.rows, &p).deleted, 1);
    assert!(original.exists());
}

#[test]
fn locked_journal_protects_entire_directx_database() {
    let (tmp, mut s) = make();
    s.kind = Kind::Verified(Format::Direct3D);
    s.path = tmp.path().join(r"Local\D3DSCache");
    let db = put(
        &s.path,
        "F4EB2D6C-ED2B-4BDD-AD9D-F913287E6768.dxcache",
        20_000,
    );
    let wal = put(
        &s.path,
        "F4EB2D6C-ED2B-4BDD-AD9D-F913287E6768.dxcache-wal",
        8000,
    );
    let shm = put(
        &s.path,
        "F4EB2D6C-ED2B-4BDD-AD9D-F913287E6768.dxcache-shm",
        1500,
    );
    let p = Progress::default();
    let scan = scan(&Catalog::isolated(&tmp), vec![s], &p, true);
    assert_eq!(scan.files(), 3);
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&wal)
        .unwrap();
    let r = clean(&Catalog::isolated(&tmp), &scan.rows, &p);
    assert_eq!((r.deleted, r.skipped), (0, 3), "{:?}", r.log);
    assert!(db.exists() && shm.exists() && wal.exists());
    drop(lock);
    let r = clean(&Catalog::isolated(&tmp), &scan.rows, &p);
    assert_eq!(r.deleted, 3, "{:?}", r.log);
    assert_eq!(r.recovered, scan.total());
    assert_eq!(r.logical, scan.logical());
}

#[test]
fn directory_pins_deny_rename_until_released() {
    let (tmp, s) = make();
    let pins = safety::validate(&s.path, true).unwrap();
    let dest = tmp.path().join("replacement");
    assert!(fs::rename(&s.path, &dest).is_err());
    drop(pins);
    fs::rename(&s.path, dest).unwrap();
}

#[test]
fn catalog_requires_both_provenance_and_exact_absolute_path() {
    let (root, s) = make();
    let cat = Catalog::isolated(&root);
    let file = put(&s.path, "0000000000000001.nvph", 4096);
    let p = Progress::default();
    let mut rows = scan(&cat, vec![s.clone()], &p, true).rows;
    assert!(rows[0].ready());
    for kind in [
        Kind::Candidate,
        Kind::Custom(1),
        Kind::Driver("NVIDIA"),
        Kind::Driver("AMD"),
        Kind::Steam,
        Kind::Verified(Format::Direct3D),
    ] {
        rows[0].spec.kind = kind;
        assert_eq!(clean(&cat, &rows, &p).deleted, 0);
        assert!(file.exists());
    }
    rows[0].spec = s.clone();
    rows[0].spec.path = s.path.join("sub");
    assert!(cat.rule(&rows[0].spec).is_none());
    rows[0].spec.path = root.path().join("DXCache");
    assert!(cat.rule(&rows[0].spec).is_none());
    assert!(file.exists());
}

#[test]
fn scan_only_and_selection_cannot_authorize_cleaning() {
    let (root, s) = make();
    let cat = Catalog::isolated(&root);
    let p = Progress::default();
    let custom = crate::config::Custom {
        name: "XCL".into(),
        path: root.path().join(r"XCL\ShaderCache"),
    };
    let files = [
        &custom.path,
        &root.path().join(r"Local\AMD\DxCache"),
        &root.path().join(r"Local\NVIDIA\VkCache"),
        &root.path().join(r"LocalLow\Intel\ShaderCache"),
    ]
    .map(|d| put(d, "aaaaaaaaaaaaaaaa.nvph", 4096));
    let yes = put(&s.path, "1234567890abcdef.nvph", 8192);
    let scan = scan(
        &cat,
        cat.discover(std::slice::from_ref(&custom), &p),
        &p,
        true,
    );
    assert_eq!(scan.files(), 5);
    assert_eq!(scan.eligible(None).count(), 1);
    let remember = std::collections::HashSet::from([custom.path]);
    assert_eq!(scan.eligible(Some(&remember)).count(), 0);
    let r = clean(&cat, &scan.rows, &p);
    assert_eq!(r.deleted, 1);
    assert!(!yes.exists() && files.iter().all(|p| p.is_file()));
}

#[test]
fn empty_missing_and_disappearing_files_are_reported() {
    let (root, s) = make();
    let cat = Catalog::isolated(&root);
    let p = Progress::default();
    let empty = scan(&cat, vec![s.clone()], &p, true);
    assert_eq!(empty.rows[0].status, "Empty");
    let missing = Spec {
        kind: Kind::Custom(0),
        path: root.path().join(r"XCL\ShaderCache"),
        ..s.clone()
    };
    assert_eq!(
        scan(&cat, vec![missing], &p, true).rows[0].status,
        "Missing"
    );
    let file = put(&s.path, "1234567890abcdef.nvph", 128);
    let rows = scan(&cat, vec![s], &p, true).rows;
    fs::remove_file(file).unwrap();
    let r = clean(&cat, &rows, &p);
    assert_eq!((r.skipped, r.deleted, r.recovered), (1, 0, 0));
    assert!(!r.log.lines.is_empty());
}

#[test]
fn replaced_ancestor_junction_never_reaches_neighbor() {
    let (root, s) = make();
    let cat = Catalog::isolated(&root);
    let p = Progress::default();
    let sub = s.path.join("0123456789abcdef");
    put(&sub, "1234567890abcdef.nvph", 10);
    let list = scan(&cat, vec![s], &p, true);
    let neighbor = root.path().join("safe");
    fs::rename(&sub, &neighbor).unwrap();
    junction::create(&neighbor, &sub).unwrap();
    let r = clean(&cat, &list.rows, &p);
    assert_eq!((r.deleted, r.skipped), (0, 1));
    assert!(neighbor.join("1234567890abcdef.nvph").is_file());
    junction::delete(&sub).unwrap();
}

#[test]
fn large_sorted_snapshot_and_bounded_logs() {
    let (root, s) = make();
    let cat = Catalog::isolated(&root);
    for i in 0..2048 {
        put(&s.path, &format!("{i:016x}.nvph"), 1);
    }
    let start = std::time::Instant::now();
    let result = scan(&cat, vec![s], &Progress::default(), true);
    eprintln!("2048-file inventory in {:?}", start.elapsed());
    assert_eq!(result.logical(), 2048);
    assert_eq!(result.rows[0].snapshot.len(), 2048);
    assert!(result.rows[0].snapshot.is_sorted_by(|a, b| a.0 < b.0));
    let mut log = crate::logging::Log::default();
    for _ in 0..222 {
        log.add(root.path(), "skip");
    }
    assert_eq!((log.lines.len(), log.omitted), (200, 22));
}
#[test]
fn deny_ambiguous_filenames_and_noncache_subtrees() {
    for path in [
        r"..\0000000000000001.bin",
        r"news\0000000000000001.nvph",
        "save.bin",
        "a.cache",
        "backup.dat",
        r"C:\cache\0000000000000001.nvph",
    ] {
        assert!(!Format::Nvidia.accepts(Path::new(path)));
    }
    assert!(!Format::Direct3D.accepts(Path::new("unrelated.dxcache")));
}
