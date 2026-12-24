mod steam;
use crate::{config::Custom, scanner::Progress};
use std::{
    env,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::{
    Win32::{System::Com::CoTaskMemFree, UI::Shell::*},
    core::GUID,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Direct3D,
    Nvidia,
}

impl Format {
    pub fn accepts(self, relative: &Path) -> bool {
        let Some(name) = relative.file_name().and_then(|s| s.to_str()) else {
            return false;
        };
        let Some((stem, ext)) = name.rsplit_once('.') else {
            return false;
        };
        let hex = |s: &str| {
            matches!(s.len(), 16 | 32 | 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
        };
        if !relative.parent().is_some_and(|parent| {
            parent.iter().all(|p| {
                p.to_str().is_some_and(|name| {
                    // Direct3D may omit leading zeroes in the folder's hexadecimal ID.
                    if self == Self::Direct3D {
                        (14..=16).contains(&name.len())
                            && name.bytes().all(|b| b.is_ascii_hexdigit())
                    } else {
                        hex(name)
                    }
                })
            })
        }) {
            return false;
        }
        match self {
            Self::Direct3D => {
                let (id, device) = stem.split_once("_VEN_").unwrap_or((stem, ""));
                id.len() == 36
                    && id.bytes().enumerate().all(|(i, b)| {
                        if matches!(i, 8 | 13 | 18 | 23) {
                            b == b'-'
                        } else {
                            b.is_ascii_hexdigit()
                        }
                    })
                    && device.len() < 96
                    && device
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'&' || b == b'_')
                    && matches!(
                        ext,
                        "dxcache" | "dxcache-wal" | "dxcache-shm" | "idx" | "val" | "lock"
                    )
            }
            Self::Nvidia => hex(stem) && matches!(ext, "nvph" | "nvgl" | "bin" | "toc" | "nvcache"),
        }
    }
}

// Shell-known folders anchor the deletion policy independently of process
// environment variables, registry Steam paths and user-editable settings.
pub(crate) fn known(id: &GUID) -> Option<PathBuf> {
    let mut ptr = null_mut();
    // SAFETY: the shell returns a CoTaskMem-allocated NUL-terminated wide string
    // on success. Copy it before freeing the allocation on either return path.
    unsafe {
        let hr = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut ptr);
        if ptr.is_null() {
            return None;
        }
        let result = (hr >= 0).then(|| {
            let mut n = 0;
            while *ptr.add(n) != 0 {
                n += 1;
            }
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(ptr, n)))
        });
        CoTaskMemFree(ptr.cast());
        result
    }
}

pub fn local_data() -> Option<PathBuf> {
    known(&FOLDERID_LocalAppData)
}
#[derive(Clone)]
pub struct Catalog {
    entries: Vec<Spec>,
    #[cfg(test)]
    fixture: bool,
}

impl Catalog {
    pub fn system() -> Self {
        Self::build(
            local_data(),
            known(&FOLDERID_LocalAppDataLow),
            known(&FOLDERID_ProgramData),
        )
    }
    fn build(local: Option<PathBuf>, low: Option<PathBuf>, data: Option<PathBuf>) -> Self {
        let entries = DEFAULTS
            .iter()
            .filter_map(|(kind, name, template)| {
                let path = if let Some(s) = template.strip_prefix(r"%LOCALAPPDATA%\") {
                    local.as_ref()?.join(s)
                } else if let Some(s) = template.strip_prefix(r"%USERPROFILE%\AppData\LocalLow\") {
                    low.as_ref()?.join(s)
                } else {
                    data.as_ref()?
                        .join(template.strip_prefix(r"%PROGRAMDATA%\")?)
                };
                Some(Spec {
                    kind: kind.clone(),
                    name: name.to_string(),
                    path,
                })
            })
            .collect();
        Self {
            entries,
            #[cfg(test)]
            fixture: false,
        }
    }
    #[cfg(test)]
    pub fn isolated(root: &tempfile::TempDir) -> Self {
        let mut c = Self::build(
            Some(root.path().join("Local")),
            Some(root.path().join("LocalLow")),
            Some(root.path().join("ProgramData")),
        );
        c.fixture = true;
        c
    }
    #[cfg(test)]
    pub fn is_fixture(&self) -> bool {
        self.fixture
    }
    pub fn rule(&self, spec: &Spec) -> Option<Format> {
        // Require the exact catalog spelling, including prefix and separators.
        self.entries
            .iter()
            .find(|item| item.path.as_os_str() == spec.path.as_os_str() && item.kind == spec.kind)
            .and_then(|item| match item.kind {
                Kind::Verified(f) => Some(f),
                _ => None,
            })
    }
    pub fn discover(&self, custom: &[Custom], progress: &Progress) -> Vec<Spec> {
        let mut items = self.entries.clone();
        progress.label("Looking for Steam libraries");
        #[cfg(test)]
        let steam = !self.fixture;
        #[cfg(not(test))]
        let steam = true;
        if steam {
            items.extend(steam::discover(progress));
        }
        items.extend(custom.iter().enumerate().map(|(i, v)| Spec {
            kind: Kind::Custom(i),
            name: v.name.clone(),
            path: v.path.clone(),
        }));
        items
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Verified(Format),
    Driver(&'static str),
    Candidate,
    Steam,
    Custom(usize),
}

#[derive(Clone, Debug)]
pub struct Spec {
    pub name: String,
    pub path: PathBuf,
    pub kind: Kind,
}

impl Spec {
    pub fn provider(&self) -> &'static str {
        match self.kind {
            Kind::Verified(Format::Direct3D) => "Microsoft",
            Kind::Verified(Format::Nvidia) => "NVIDIA",
            Kind::Driver(v) => v,
            Kind::Candidate => "NVIDIA",
            Kind::Steam => "Steam",
            Kind::Custom(_) => "Custom",
        }
    }
    pub fn custom(&self) -> bool {
        matches!(self.kind, Kind::Custom(_))
    }
}

use Kind::{Candidate, Driver};
const DEFAULTS: &[(Kind, &str, &str)] = &[
    (
        Kind::Verified(Format::Direct3D),
        "DirectX shaders",
        r"%LOCALAPPDATA%\D3DSCache",
    ),
    (
        Kind::Verified(Format::Nvidia),
        "DirectX",
        r"%LOCALAPPDATA%\NVIDIA\DXCache",
    ),
    (
        Kind::Verified(Format::Nvidia),
        "OpenGL / Vulkan",
        r"%LOCALAPPDATA%\NVIDIA\GLCache",
    ),
    (Candidate, "Vulkan", r"%LOCALAPPDATA%\NVIDIA\VkCache"),
    (
        Kind::Verified(Format::Nvidia),
        "DirectX · LocalLow",
        r"%USERPROFILE%\AppData\LocalLow\NVIDIA\DXCache",
    ),
    (
        Kind::Verified(Format::Nvidia),
        "DirectX · Per driver",
        r"%USERPROFILE%\AppData\LocalLow\NVIDIA\PerDriverVersion\DXCache",
    ),
    (
        Candidate,
        "OpenGL · Per driver",
        r"%USERPROFILE%\AppData\LocalLow\NVIDIA\PerDriverVersion\GLCache",
    ),
    (
        Kind::Verified(Format::Nvidia),
        "Legacy shaders",
        r"%PROGRAMDATA%\NVIDIA Corporation\NV_Cache",
    ),
    (Driver("AMD"), "DirectX", r"%LOCALAPPDATA%\AMD\DxCache"),
    (
        Driver("AMD"),
        "DirectX compiler",
        r"%LOCALAPPDATA%\AMD\DxcCache",
    ),
    (Driver("AMD"), "OpenGL", r"%LOCALAPPDATA%\AMD\GLCache"),
    (Driver("AMD"), "Vulkan", r"%LOCALAPPDATA%\AMD\VkCache"),
    (
        Driver("Intel"),
        "Shader cache",
        r"%LOCALAPPDATA%\Intel\ShaderCache",
    ),
    (
        Driver("Intel"),
        "Shaders · LocalLow",
        r"%USERPROFILE%\AppData\LocalLow\Intel\ShaderCache",
    ),
];

pub fn expand(template: &str) -> Option<PathBuf> {
    let (var, suffix) = template.strip_prefix('%')?.split_once(r"%\")?;
    if !matches!(
        var,
        "LOCALAPPDATA" | "USERPROFILE" | "PROGRAMDATA" | "ProgramFiles(x86)" | "ProgramFiles"
    ) || suffix.contains('%')
    {
        return None;
    }
    let base = PathBuf::from(env::var_os(var)?);
    base.is_absolute().then(|| base.join(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct3d_directory_hash_lengths_are_provider_specific() {
        for dir in ["3c3ec5b9aade76", "387a085e9652e71", "1148c508e1742f1c"] {
            let path = Path::new(dir).join("F4EB2D6C-ED2B-4BDD-AD9D-F913287E6768.dxcache");
            assert!(Format::Direct3D.accepts(&path));
        }
        assert!(!Format::Direct3D.accepts(Path::new(
            r"docs\F4EB2D6C-ED2B-4BDD-AD9D-F913287E6768.dxcache"
        )));
        assert!(!Format::Nvidia.accepts(Path::new(r"387a085e9652e71\123456789abcdef0.nvph")));
    }
    #[test]
    fn expands_only_trusted_variables() {
        let root = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap());
        assert_eq!(
            expand(r"%LOCALAPPDATA%\D3DSCache").unwrap(),
            root.join("D3DSCache")
        );
        assert!(expand(r"%UNSET%\Cache").is_none());
        assert!(expand(r"%TEMP%\Cache").is_none());
        assert!(expand("relative").is_none());
    }
}
