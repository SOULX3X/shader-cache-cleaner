use std::{
    env,
    ffi::OsString,
    fs, io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink},
    },
    core::{Interface, PCWSTR},
};
use windows_sys::Win32::{
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs},
};

#[derive(Clone, Copy)]
pub enum Location {
    Desktop,
    StartMenu,
}

pub struct Shortcuts {
    pub desktop: Result<bool, String>,
    pub start_menu: Result<bool, String>,
    pub error: Option<String>,
}

impl Shortcuts {
    pub fn inspect() -> Self {
        Self {
            desktop: status(Location::Desktop).map_err(|e| e.to_string()),
            start_menu: status(Location::StartMenu).map_err(|e| e.to_string()),
            error: None,
        }
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn link_path(location: Location) -> io::Result<PathBuf> {
    let id = match location {
        Location::Desktop => &FOLDERID_Desktop,
        Location::StartMenu => &FOLDERID_Programs,
    };
    let folder = crate::cache::known(id)
        .ok_or_else(|| io::Error::other("Windows shortcut folder unavailable"))?;
    Ok(folder.canonicalize()?.join("Shader Cache Cleaner.lnk"))
}

struct Com(bool);
impl Com {
    fn new() -> windows::core::Result<Self> {
        // A thread that already uses another COM apartment can use that apartment.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.0 == 0x80010106u32 as i32 {
            return Ok(Self(false));
        }
        hr.ok()?;
        Ok(Self(true))
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn shell_link() -> windows::core::Result<IShellLinkW> {
    unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
}

fn owns_link(path: &Path, exe: &Path) -> Result<bool, Box<dyn std::error::Error>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
        Ok(m) if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
            return Err("Shortcut location already contains an unrelated file.".into());
        }
        Ok(_) => {}
    }
    let _com = Com::new()?;
    let link = shell_link()?;
    let persist: IPersistFile = link.cast()?;
    let mut target = vec![0u16; 32768];
    let mut args = [0u16; 2];
    unsafe {
        persist.Load(PCWSTR(wide(path).as_ptr()), STGM_READ)?;
        link.GetPath(&mut target, null_mut(), SLGP_RAWPATH.0 as u32)?;
        link.GetArguments(&mut args)?;
    }
    let end = target.iter().position(|&c| c == 0).unwrap_or(target.len());
    let target = PathBuf::from(OsString::from_wide(&target[..end]));
    if args[0] != 0 || target.canonicalize().ok().as_deref() != Some(exe) {
        return Err("A shortcut with this name points to another application or location.".into());
    }
    Ok(true)
}

fn status(location: Location) -> Result<bool, Box<dyn std::error::Error>> {
    owns_link(&link_path(location)?, &env::current_exe()?.canonicalize()?)
}

pub fn set(location: Location, enabled: bool) -> Result<bool, String> {
    let result = (|| -> Result<bool, Box<dyn std::error::Error>> {
        set_link(&link_path(location)?, &env::current_exe()?, enabled)
    })();
    result.map_err(|e| e.to_string())
}

fn set_link(path: &Path, exe: &Path, enabled: bool) -> Result<bool, Box<dyn std::error::Error>> {
    let owned = owns_link(path, &exe.canonicalize()?)?;
    if owned == enabled {
        return Ok(owned);
    }
    if !enabled {
        fs::remove_file(path)?;
        return Ok(false);
    }
    let _com = Com::new()?;
    let link = shell_link()?;
    let persist: IPersistFile = link.cast()?;
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("Shortcut directory unavailable"))?;
    let temporary = tempfile::Builder::new()
        .prefix(".scc-")
        .suffix(".lnk")
        .tempfile_in(dir)?
        .into_temp_path();
    let working = exe
        .parent()
        .ok_or_else(|| io::Error::other("Executable directory unavailable"))?;
    unsafe {
        link.SetPath(PCWSTR(wide(exe).as_ptr()))?;
        link.SetWorkingDirectory(PCWSTR(wide(working).as_ptr()))?;
        link.SetIconLocation(PCWSTR(wide(exe).as_ptr()), 0)?;
        link.SetDescription(windows::core::w!("Shader Cache Cleaner"))?;
        persist.Save(PCWSTR(wide(&temporary).as_ptr()), false)?;
    }
    temporary.persist_noclobber(path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn creates_and_removes_only_matching_shortcut() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .canonicalize()
            .unwrap()
            .join("Shader Cache Cleaner.lnk");
        let exe = env::current_exe().unwrap();
        assert!(!owns_link(&path, &exe.canonicalize().unwrap()).unwrap());
        assert!(set_link(&path, &exe, true).unwrap());
        assert!(owns_link(&path, &exe.canonicalize().unwrap()).unwrap());
        let other = dir.path().join("other.exe");
        fs::write(&other, b"unrelated").unwrap();
        assert!(set_link(&path, &other, false).is_err());
        assert!(path.exists());
        assert!(!set_link(&path, &exe, false).unwrap());
        assert!(!path.exists());
        fs::write(&path, b"unrelated").unwrap();
        assert!(set_link(&path, &exe, true).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"unrelated");
    }
}
