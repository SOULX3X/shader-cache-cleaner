use crate::safety;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::fs::MetadataExt,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortOrder {
    #[default]
    SizeLargest,
    SizeSmallest,
    NameAscending,
    NameDescending,
    FilesMost,
    FilesFewest,
    Provider,
    Discovery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RowSource {
    BuiltIn,
    Steam,
    Custom(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowKey {
    pub path: PathBuf,
    pub source: RowSource,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableOrder {
    pub sort: SortOrder,
    pub rows: Vec<RowKey>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub auto_scan: bool,
    pub auto_update: bool,
    pub extra_confirm: bool,
    pub custom: Vec<Custom>,
    pub table_order: TableOrder,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            auto_scan: true,
            auto_update: true,
            extra_confirm: false,
            custom: Vec::new(),
            table_order: TableOrder::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Storage {
    #[default]
    LocalAppData,
    BesideExecutable,
}

impl Storage {
    pub fn path(self) -> io::Result<PathBuf> {
        match self {
            Self::BesideExecutable => {
                Ok(env::current_exe()?.with_file_name("ShaderCacheCleaner.portable.json"))
            }
            Self::LocalAppData => {
                let dir = crate::cache::local_data()
                    .ok_or_else(|| safety::invalid("Local AppData unavailable"))?;
                Ok(dir.join("ShaderCacheCleaner").join("settings.json"))
            }
        }
    }
}

pub struct Preferences {
    pub settings: Settings,
    pub storage: Option<Storage>,
    pub message: Option<String>,
}

fn read(path: &Path) -> io::Result<Settings> {
    let mut text = String::new();
    safety::plain_read(path)?
        .take(1_048_577)
        .read_to_string(&mut text)?;
    if text.len() > 1_048_576 {
        return Err(safety::invalid("Oversized settings file"));
    }
    let settings: Settings = serde_json::from_str(&text)?;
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
    Ok(settings)
}

pub fn load() -> Preferences {
    load_paths(
        Storage::BesideExecutable.path(),
        Storage::LocalAppData.path(),
    )
}

fn load_paths(beside: io::Result<PathBuf>, local: io::Result<PathBuf>) -> Preferences {
    let mut unavailable = None;
    for (storage, path) in [
        (Storage::BesideExecutable, beside),
        (Storage::LocalAppData, local),
    ] {
        let path = match path {
            Ok(path) => path,
            Err(error) => {
                unavailable = Some(error.to_string());
                continue;
            }
        };
        let result = match fs::symlink_metadata(&path) {
            Ok(_) => read(&path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => Err(e),
        };
        return match result {
            Ok(settings) => Preferences {
                settings,
                storage: Some(storage),
                message: None,
            },
            Err(e) => Preferences {
                settings: Settings::default(),
                storage: Some(storage),
                message: Some(format!("Could not load settings. Using defaults. {e}")),
            },
        };
    }
    Preferences {
        settings: Settings::default(),
        storage: None,
        message: unavailable,
    }
}

fn plain_destination(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.is_file()
                && metadata.file_attributes()
                    & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                    == 0 =>
        {
            Ok(true)
        }
        Ok(_) => Err(safety::invalid("Settings path is not a regular file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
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
        match fs::create_dir(dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
    }
    let _guard = safety::pin(dir)?;
    plain_destination(path)?;
    let data = serde_json::to_vec_pretty(settings)?;
    if data.len() > 1_048_576 {
        return Err(safety::invalid("Settings exceed 1 MiB"));
    }
    let mut file = tempfile::Builder::new()
        .prefix(".shader-cleaner-")
        .tempfile_in(dir)?;
    file.write_all(&data)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn save(settings: &Settings, storage: Storage, previous: Option<Storage>) -> io::Result<()> {
    let destination = storage.path()?;
    if previous == Some(Storage::BesideExecutable) && storage == Storage::LocalAppData {
        return move_to_local(settings, &Storage::BesideExecutable.path()?, &destination);
    }
    write(&destination, settings)
}

fn move_to_local(settings: &Settings, beside: &Path, local: &Path) -> io::Result<()> {
    let dir = beside
        .parent()
        .ok_or_else(|| safety::invalid("Missing executable directory"))?;
    let _guard = safety::pin(dir)?;
    let exists = plain_destination(beside)?;
    write(local, settings)?;
    // The beside-EXE file overrides Local AppData on launch, so retire it
    // only after the new settings have been saved.
    if exists && plain_destination(beside)? {
        fs::remove_file(beside)?;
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
        write(&json, &s).unwrap();
        let mut s = read(&json).unwrap();
        assert_eq!(s.custom[0].path, path);
        s.custom.clear();
        write(&json, &s).unwrap();
        assert!(read(&json).unwrap().custom.is_empty());
        assert!(path.join("shader.bin").exists());
    }

    #[test]
    fn asks_only_when_no_configuration_exists() {
        let root = tempfile::tempdir().unwrap();
        let portable = root.path().join("ShaderCacheCleaner.portable.json");
        let local = root.path().join("settings.json");
        let load = || load_paths(Ok(portable.clone()), Ok(local.clone()));
        assert_eq!(load().storage, None);
        let settings = Settings {
            theme: Theme::Dark,
            table_order: TableOrder {
                sort: SortOrder::FilesMost,
                rows: vec![RowKey {
                    path: root.path().join("Cache"),
                    source: RowSource::BuiltIn,
                }],
            },
            ..Settings::default()
        };
        write(&local, &settings).unwrap();
        assert_eq!(load().storage, Some(Storage::LocalAppData));
        write(&portable, &Settings::default()).unwrap();
        assert_eq!(load().storage, Some(Storage::BesideExecutable));
        move_to_local(&settings, &portable, &local).unwrap();
        let loaded = load();
        assert_eq!(loaded.storage, Some(Storage::LocalAppData));
        assert_eq!(loaded.settings.theme, Theme::Dark);
        assert_eq!(loaded.settings.table_order, settings.table_order);
        assert!(!portable.exists());
    }

    #[test]
    fn ignores_legacy_cache_selections() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("settings.json");
        fs::write(
            &path,
            r#"{"remember":true,"selected":["C:/Cache"],"theme":"Dark"}"#,
        )
        .unwrap();
        let settings = read(&path).unwrap();
        assert_eq!(settings.theme, Theme::Dark);
        write(&path, &settings).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert!(value.get("selected").is_none());
        assert!(value.get("remember").is_none());
    }

    #[test]
    fn failed_migration_keeps_the_active_portable_settings() {
        let root = tempfile::tempdir().unwrap();
        let portable = root.path().join("ShaderCacheCleaner.portable.json");
        let blocked = root.path().join("settings.json");
        fs::create_dir(&blocked).unwrap();
        write(&portable, &Settings::default()).unwrap();
        assert!(move_to_local(&Settings::default(), &portable, &blocked).is_err());
        assert!(read(&portable).is_ok());
    }
}
