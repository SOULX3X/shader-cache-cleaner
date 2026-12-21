use crate::safety;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Custom {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub remember: bool,
    pub auto_scan: bool,
    pub auto_update: bool,
    pub extra_confirm: bool,
    pub selected: HashSet<PathBuf>,
    pub custom: Vec<Custom>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            remember: true,
            auto_scan: true,
            auto_update: true,
            extra_confirm: false,
            selected: HashSet::new(),
            custom: Vec::new(),
        }
    }
}

fn location(portable: bool) -> io::Result<PathBuf> {
    if portable {
        Ok(env::current_exe()?.with_file_name("ShaderCacheCleaner.portable.json"))
    } else {
        let dir = crate::cache::local_data()
            .ok_or_else(|| safety::invalid("Local AppData unavailable"))?;
        Ok(dir.join("ShaderCacheCleaner").join("settings.json"))
    }
}

fn read(path: &Path) -> io::Result<Settings> {
    let mut text = String::new();
    safety::plain_read(path)?
        .take(1_048_577)
        .read_to_string(&mut text)?;
    if text.len() > 1_048_576 {
        return Err(safety::invalid("Oversized settings file"));
    }
    let mut settings: Settings = serde_json::from_str(&text)?;
    if settings.custom.len() > 256
        || settings
            .custom
            .iter()
            .any(|item| item.name.chars().count() > 80 || item.name.chars().any(char::is_control))
    {
        return Err(safety::invalid(
            "Invalid or oversized list of custom entries",
        ));
    }
    if !settings.remember {
        settings.selected.clear();
    }
    Ok(settings)
}

pub fn load() -> (Settings, bool, Option<String>) {
    let portable = location(true).is_ok_and(|p| fs::symlink_metadata(p).is_ok());
    match location(portable).and_then(|p| read(&p)) {
        Ok(settings) => (settings, portable, None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (Settings::default(), portable, None),
        Err(e) => (
            Settings::default(),
            portable,
            Some(format!("Could not load settings. Using defaults. {e}")),
        ),
    }
}

fn write(path: &Path, settings: &Settings) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| safety::invalid("Missing settings directory"))?;
    if !dir.try_exists()? {
        let parent = dir
            .parent()
            .ok_or_else(|| safety::invalid("Invalid settings folder"))?;
        let _parent = safety::pin(parent)?;
        fs::create_dir(dir)?;
    }
    let _guard = safety::pin(dir)?;
    let temp = dir.join(format!(".shader-cleaner-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| {
        let data = serde_json::to_vec_pretty(settings)?;
        if data.len() > 1_048_576 {
            return Err(safety::invalid("Settings exceed 1 MiB"));
        }
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn save(settings: &Settings, portable: bool, was_portable: bool) -> io::Result<()> {
    write(&location(portable)?, settings)?;
    if was_portable && !portable {
        let old = location(true)?;
        if old.is_file() {
            fs::remove_file(old)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_round_trip_and_removing_entry_preserves_files() {
        let root = tempfile::tempdir().unwrap();
        let json = root.path().join("settings.json");
        let path = root.path().join("シェーダーCache");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("shader.bin"), b"data").unwrap();
        let mut s = Settings::default();
        s.custom.push(Custom {
            name: "VIctory".into(),
            path: path.clone(),
        });
        s.selected.insert(path.clone());
        write(&json, &s).unwrap();
        let mut s = read(&json).unwrap();
        assert_eq!(s.custom[0].path, path);
        s.custom.clear();
        s.remember = false;
        write(&json, &s).unwrap();
        assert!(read(&json).unwrap().selected.is_empty());
        assert!(path.join("shader.bin").exists());
    }
}
