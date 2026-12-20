use super::{Kind, Spec, expand};
use crate::{safety, scanner::Progress};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
};

fn roots() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for (hive, key, value) in [
        (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Valve\Steam", "InstallPath"),
    ] {
        if let Ok(path) = RegKey::predef(hive)
            .open_subkey(key)
            .and_then(|k| k.get_value::<String, _>(value))
        {
            paths.push(normalize(&path));
        }
    }
    paths.extend(expand(r"%ProgramFiles(x86)%\Steam"));
    paths.extend(expand(r"%ProgramFiles%\Steam"));
    paths
}

fn normalize(v: &str) -> PathBuf {
    PathBuf::from(v.replace('/', r"\").trim_end_matches('\\'))
}

// Only bounded, UTF-8 text metadata is read. No shader payloads are opened for reading.
fn metadata(dir: &Path, name: &str) -> Option<String> {
    let _pins = safety::pin(dir).ok()?;
    pinned_metadata(dir, name)
}
fn pinned_metadata(dir: &Path, name: &str) -> Option<String> {
    let mut text = String::new();
    let limit = 2 * 1024 * 1024;
    safety::plain_read(&dir.join(name))
        .ok()?
        .take(limit + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= limit as usize).then_some(text)
}

// VDF quoted keys and values, including old numeric library keys. Keys inside
// the "apps" table are numeric too, but their sizes aren't absolute paths.
fn pairs(text: &str) -> Vec<(String, String)> {
    let mut result = Vec::new();
    let mut input = text.chars().peekable();
    let mut key = None;
    while let Some(c) = input.next() {
        match c {
            '{' | '}' => key = None,
            '/' if input.peek() == Some(&'/') => {
                for c in input.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut s = String::new();
                let mut done = false;
                while let Some(c) = input.next() {
                    if c == '"' {
                        done = true;
                        break;
                    }
                    if c == '\\' && matches!(input.peek(), Some('\\' | '"')) {
                        if let Some(escaped) = input.next() {
                            s.push(escaped);
                        }
                    } else {
                        s.push(c);
                    }
                }
                if !done {
                    break;
                }
                if let Some(k) = key.take() {
                    result.push((k, s));
                } else {
                    key = Some(s.to_ascii_lowercase());
                }
            }
            _ => {}
        }
    }
    result
}

fn libraries(text: &str) -> Vec<PathBuf> {
    pairs(text)
        .into_iter()
        .filter_map(|(k, v)| {
            let path = normalize(&v);
            ((k == "path" || k.parse::<u32>().is_ok()) && path.is_absolute()).then_some(path)
        })
        .collect()
}

fn games(library: &Path, progress: &Progress) -> Vec<Spec> {
    let mut specs = vec![];
    let apps = library.join("steamapps");
    let shaders = apps.join("shadercache");
    let Ok(_pins) = safety::pin(&shaders) else {
        return specs;
    };
    let Ok(dirs) = fs::read_dir(&shaders) else {
        return specs;
    };
    for entry in dirs.flatten() {
        if progress.stopped() {
            break;
        }
        let Some(id) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if id == 0 || entry.file_name() != std::ffi::OsStr::new(&id.to_string()) {
            continue;
        }
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let label = pinned_metadata(&apps, &format!("appmanifest_{id}.acf"))
            .and_then(|t| {
                pairs(&t)
                    .into_iter()
                    .find(|(k, v)| k == "name" && !v.trim().is_empty())
                    .map(|(_, name)| {
                        name.chars()
                            .filter(|c| !c.is_control())
                            .take(100)
                            .collect::<String>()
                    })
            })
            .unwrap_or_else(|| format!("App {id}"));
        specs.push(Spec {
            name: label,
            kind: Kind::Steam,
            path: entry.path(),
        });
    }
    specs.sort_by(|a, b| a.name.cmp(&b.name));
    specs
}

pub fn discover(progress: &Progress) -> Vec<Spec> {
    let mut paths = roots();
    let mut seen = HashSet::new();
    paths.retain(|p| seen.insert(safety::key(p)));
    seen.clear();
    for root in paths.clone() {
        for sub in ["steamapps", "config"] {
            if progress.stopped() {
                return vec![];
            }
            if let Some(text) = metadata(&root.join(sub), "libraryfolders.vdf") {
                paths.extend(libraries(&text));
            }
        }
    }
    paths
        .into_iter()
        .take_while(|_| !progress.stopped())
        .filter(|p| seen.insert(safety::key(p)))
        .flat_map(|p| games(&p, progress))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_and_new_library_paths() {
        let vdf = r#""libraryfolders" { "0" { "path" "C:\\Games\\Steam" "apps" { "42" "1024" } } "1" "D:\\SteamLibrary" }"#;
        assert_eq!(
            libraries(vdf),
            [
                PathBuf::from(r"C:\Games\Steam"),
                PathBuf::from(r"D:\SteamLibrary")
            ]
        );
    }
    #[test]
    fn only_numeric_games_with_optional_names() {
        let dir = tempfile::tempdir().unwrap();
        let apps = dir.path().join("steamapps");
        for name in ["480", "77", "common", "-2"] {
            fs::create_dir_all(apps.join("shadercache").join(name)).unwrap();
        }
        fs::write(
            apps.join("appmanifest_480.acf"),
            r#""AppState" { "name" "Space Game" }"#,
        )
        .unwrap();
        let g = games(dir.path(), &Progress::default());
        assert_eq!(g.len(), 2);
        assert_eq!(g[1].name, "Space Game");
    }
}
