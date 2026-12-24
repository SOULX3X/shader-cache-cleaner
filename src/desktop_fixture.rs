//! This entire module and the alternate folder constructor are compiled only
//! into the Rust test executable. No environment variable enables it.
use crate::{
    cache::Catalog,
    config::{Custom, Preferences, Settings, Storage, Theme},
};
use std::{
    fs,
    os::windows::fs::{OpenOptionsExt, symlink_file},
    path::Path,
};

fn create(p: &Path, n: usize) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, vec![37; n]).unwrap();
}

#[test]
#[ignore = "Interactive desktop QA. Run alone with --ignored --nocapture"]
fn desktop_cleanup() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    let cat = Catalog::isolated(&tmp);
    let test = base.join(r"Local\NVIDIA\DXCache");
    let dummy = |i: u32| test.join(format!("{i:016x}.nvph"));
    let a = dummy(1);
    let b = dummy(2);
    let busy = dummy(3);
    let protected = dummy(4);
    create(&a, 8192);
    create(&b, 16384);
    create(&busy, 4096);
    create(&protected, 4096);
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&busy)
        .unwrap();
    let original = fs::metadata(&protected).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&protected, readonly).unwrap();
    let other = base.join("neighbor").join("5555555555555555.nvph");
    create(&other, 1000);
    let junction = test.join("ffffffffffffffff");
    junction::create(other.parent().unwrap(), &junction).unwrap();
    if let Err(e) = symlink_file(&other, dummy(9)) {
        eprintln!("Fixture symlink unavailable: {e}");
    }
    let unrelated = test.join("game-save.bin");
    create(&unrelated, 123);
    let custom = base.join("XCL").join("ShaderCache");
    let untouched = [
        base.join(r"Local\D3DSCache\F4EB2D6C-ED2B-4BDD-AD9D-F913287E6768.dxcache"),
        base.join(r"Local\NVIDIA\GLCache\aaaaaaaaaaaaaaaa.bin"),
        base.join(r"Local\NVIDIA\GLCache\aaaaaaaaaaaaaaaa.toc"),
        base.join(r"Local\NVIDIA\VkCache\bbbbbbbbbbbbbbbb.nvph"),
        base.join(r"Local\AMD\DxCache\data.cache"),
        base.join(r"Local\Intel\ShaderCache\cccccccccccccccc"),
        custom.join("shader.bin"),
    ];
    for f in &untouched {
        create(f, 8192);
    }
    let settings = Settings {
        theme: Theme::Dark,
        custom: vec![Custom {
            name: "XCL fixture".into(),
            path: custom,
        }],
        ..Settings::default()
    };
    eprintln!("ISOLATED FIXTURE {}", base.display());
    crate::run(
        cat,
        Preferences {
            settings,
            storage: Some(Storage::LocalAppData),
            message: None,
        },
        "Shader Cache Cleaner · Isolated QA",
    )
    .unwrap();
    drop(lock);
    fs::set_permissions(&protected, original).unwrap();
    assert!(junction::exists(&junction).unwrap());
    junction::delete(&junction).unwrap();
    assert!(
        untouched
            .iter()
            .all(|p| fs::read(p).unwrap() == vec![37; 8192])
    );
    for (p, n) in [
        (&other, 1000),
        (&busy, 4096),
        (&protected, 4096),
        (&unrelated, 123),
    ] {
        assert_eq!(fs::read(p).unwrap(), vec![37; n]);
    }
    assert!(
        test.is_dir() && !a.exists() && !b.exists(),
        "Expected only the two writable NVIDIA fixture files to be cleaned"
    );
}
