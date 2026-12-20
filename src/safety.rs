//! All mutation goes through the handles in this module. Paths from settings,
//! Steam metadata and directory entries are untrusted.
use std::{
    env,
    fs::{self, File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::*;

pub fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub fn regular_name(s: &str) -> bool {
    !s.is_empty()
        && !s.ends_with([' ', '.'])
        && !s.contains([':', '/', '\\', '*', '?', '"', '<', '>', '|'])
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && !matches!(
            s.split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase()
                .as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "CONIN$"
                | "CONOUT$"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}

fn local(path: &Path) -> io::Result<()> {
    let raw = path
        .to_str()
        .ok_or_else(|| invalid("Invalid Unicode path"))?;
    let bytes = raw.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || !raw[3..].split('\\').all(regular_name)
    {
        return Err(invalid(
            "Choose a local absolute folder without traversal, device names or streams",
        ));
    }
    let drive = [bytes[0] as u16, 58, 92, 0];
    // SAFETY: drive is a NUL-terminated UTF-16 drive root.
    if unsafe { GetDriveTypeW(drive.as_ptr()) } != 3 {
        return Err(invalid("Only fixed local drives are supported"));
    }
    Ok(())
}

pub fn key(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().replace('/', "\\").to_lowercase())
}

pub fn overlaps(a: &Path, b: &Path) -> bool {
    let (a, b) = (key(a), key(b));
    a.starts_with(&b) || b.starts_with(a)
}

fn protected(path: &Path, custom: bool) -> io::Result<()> {
    let p = key(path);
    let parts: Vec<_> = p.iter().skip(2).map(|s| s.to_str().unwrap_or("")).collect();
    let leaf = parts.last().copied().unwrap_or("");
    if parts.len() < 2
        || (parts.first() == Some(&"users") && parts.len() <= 2)
        || parts.iter().any(|v| {
            matches!(
                *v,
                "windows"
                    | "windows.old"
                    | "system32"
                    | "syswow64"
                    | "winsxs"
                    | "drivers"
                    | "driverstore"
                    | "system volume information"
                    | "$recycle.bin"
                    | "recovery"
                    | "boot"
                    | "efi"
                    | "windowsapps"
                    | "saves"
                    | "savegames"
                    | "save data"
                    | "saved games"
                    | "userdata"
                    | "profiles"
                    | "save"
            )
        })
        || matches!(
            leaf,
            "users"
                | "appdata"
                | "local"
                | "locallow"
                | "roaming"
                | "documents"
                | "pictures"
                | "music"
                | "desktop"
                | "videos"
                | "downloads"
                | "programdata"
                | "temp"
                | "program files"
                | "program files (x86)"
                | "steam"
                | "steamapps"
                | "common"
                | "games"
        )
        || ["SystemRoot", "WINDIR"]
            .iter()
            .filter_map(env::var_os)
            .any(|s| p.starts_with(key(Path::new(&s))))
        || [
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "PROGRAMDATA",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "TEMP",
            "PUBLIC",
        ]
        .iter()
        .filter_map(env::var_os)
        .any(|s| key(Path::new(&s)).starts_with(&p))
    {
        return Err(invalid("Protected or overly broad folder"));
    }
    if custom {
        let suffix = leaf.replace([' ', '-', '_'], "");
        if parts.len() < 3
            || !(suffix.ends_with("cache")
                || suffix.ends_with("caches")
                || matches!(
                    suffix.as_str(),
                    "shaders" | "shader" | "pipelines" | "shaderdata"
                ))
            || (suffix == "cache" && parts.len() < 4)
            || parts.iter().any(|v| {
                matches!(
                    *v,
                    "microsoft"
                        | "packages"
                        | "program files"
                        | "program files (x86)"
                        | "steamapps"
                        | "programdata"
                        | "onedrive"
                )
            })
        {
            return Err(invalid(
                "Use a dedicated shader or cache subfolder outside protected application directories",
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Identity(u32, u32, u32, u64);

fn info(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the borrowed file stays open and the output structure is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

fn identity(info: &BY_HANDLE_FILE_INFORMATION) -> Identity {
    let time = info.ftCreationTime;
    Identity(
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
        (time.dwHighDateTime as u64) << 32 | time.dwLowDateTime as u64,
    )
}

fn verify_name(file: &File, path: &Path) -> io::Result<()> {
    let mut buffer = vec![0u16; path.as_os_str().encode_wide().count() + 5];
    // SAFETY: buffer has the stated capacity, and the file is open.
    let n = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            0,
        )
    } as usize;
    if n == 0 {
        return Err(io::Error::last_os_error());
    }
    if n >= buffer.len() {
        return Err(invalid("Path alias or folder changed"));
    }
    let actual = String::from_utf16(&buffer[..n]).map_err(|_| invalid("Invalid final path"))?;
    let final_name = actual
        .strip_prefix(r"\\?\")
        .ok_or_else(|| invalid("Unexpected device path"))?;
    if key(Path::new(final_name)) != key(path) {
        return Err(invalid("Final path does not match the requested path"));
    }
    Ok(())
}

// Keep every ancestor open without FILE_SHARE_DELETE. Windows then prevents
// ordinary rename/replacement while the directory or its children are in use.
pub struct Pinned {
    _handles: Vec<File>,
    pub id: Identity,
}

pub fn pin_dir(path: &Path) -> io::Result<File> {
    directory_handle(path, FILE_SHARE_READ | FILE_SHARE_WRITE)
}
fn directory_handle(path: &Path, sharing: u32) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY)
        .share_mode(sharing)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let attr = file.metadata()?.file_attributes();
    if attr & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != FILE_ATTRIBUTE_DIRECTORY
    {
        return Err(invalid(
            "Not a plain directory. Links and junctions are blocked",
        ));
    }
    Ok(file)
}

pub fn pin(path: &Path) -> io::Result<Pinned> {
    local(path)?;
    let mut prefix = PathBuf::new();
    let mut handles = Vec::new();
    for (index, piece) in path.components().enumerate() {
        prefix.push(piece);
        if index >= 2 {
            handles.push(pin_dir(&prefix)?);
        }
    }
    let handle = handles.last().ok_or_else(|| invalid("Invalid root"))?;
    // GetFinalPathNameByHandleW with FILE_NAME_NORMALIZED canonicalizes this handle.
    verify_name(handle, path)?;
    let id = identity(&info(handle)?);
    Ok(Pinned {
        _handles: handles,
        id,
    })
}

pub fn validate(path: &Path, custom: bool) -> io::Result<Pinned> {
    local(path)?;
    protected(path, custom)?;
    pin(path)
}

pub fn plain_read(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let md = file.metadata()?;
    if !md.is_file() || md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(invalid("Expected a regular file"));
    }
    Ok(file)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    id: Identity,
    modified: u64,
    pub bytes: u64,
    pub allocation: u64,
}
fn allocated_bytes(file: &File, attributes: u32) -> io::Result<u64> {
    // SAFETY: each query borrows the same live file and passes a matching
    // class, output buffer, and exact size in bytes.
    unsafe {
        if attributes & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_SPARSE_FILE) != 0 {
            let mut compressed = FILE_COMPRESSION_INFO::default();
            if GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileCompressionInfo,
                (&raw mut compressed).cast(),
                size_of::<FILE_COMPRESSION_INFO>() as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            return Ok(compressed.CompressedFileSize.max(0) as u64);
        }
        let mut standard = FILE_STANDARD_INFO::default();
        if GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStandardInfo,
            (&raw mut standard).cast(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(standard.AllocationSize.max(0) as u64)
    }
}

fn stamp(file: &File) -> io::Result<Stamp> {
    let data = info(file)?;
    if data.dwFileAttributes
        & (FILE_ATTRIBUTE_DIRECTORY
            | FILE_ATTRIBUTE_REPARSE_POINT
            | FILE_ATTRIBUTE_SYSTEM
            | FILE_ATTRIBUTE_OFFLINE)
        != 0
        || data.nNumberOfLinks != 1
    {
        return Err(invalid("Protected, linked or offline file"));
    }
    let time = data.ftLastWriteTime;
    Ok(Stamp {
        id: identity(&data),
        allocation: allocated_bytes(file, data.dwFileAttributes)?,
        modified: (time.dwHighDateTime as u64) << 32 | time.dwLowDateTime as u64,
        bytes: (data.nFileSizeHigh as u64) << 32 | data.nFileSizeLow as u64,
    })
}

pub fn inspect(path: &Path) -> io::Result<Stamp> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    stamp(&file)
}

pub struct Target {
    file: File,
    path: PathBuf,
    pub stamp: Stamp,
}

/// Only an approved catalog entry with its original root identity can issue
/// delete handles. Pin each relative parent before opening the next component.
pub struct Authorized<'a> {
    root: &'a Path,
    rule: crate::cache::Format,
    _guard: Pinned,
    _root: File,
    parent: PathBuf,
    children: Vec<File>,
}
pub fn authorize<'a>(
    catalog: &crate::cache::Catalog,
    row: &'a crate::scanner::Row,
) -> io::Result<Authorized<'a>> {
    let rule = catalog
        .rule(&row.spec)
        .filter(|f| Some(*f) == row.rule)
        .ok_or_else(|| invalid("Scan-only folder"))?;
    let root = &row.spec.path;
    let guard = validate(root, false)?;
    if Some(guard.id) != row.id {
        return Err(invalid("Cache root changed. Scan again."));
    }
    let write_guard = directory_handle(root, FILE_SHARE_READ)?;
    Ok(Authorized {
        root,
        rule,
        _guard: guard,
        _root: write_guard,
        parent: PathBuf::new(),
        children: Vec::new(),
    })
}
impl Authorized<'_> {
    pub fn prepare(&mut self, relative: &Path, expected: Stamp) -> io::Result<Target> {
        if !self.rule.accepts(relative)
            || !relative
                .to_str()
                .is_some_and(|s| s.split('\\').all(regular_name))
        {
            return Err(invalid("Unverified relative cache path"));
        }
        let path = self.root.join(relative);
        if !path.starts_with(self.root) {
            return Err(invalid("Outside approved cache"));
        }
        let parent = relative
            .parent()
            .ok_or_else(|| invalid("Missing relative parent"))?;
        if self.parent != parent {
            self.children.clear();
            self.parent.clear();
            let mut dir = self.root.to_owned();
            let mut pins = Vec::new();
            for part in parent.iter() {
                dir.push(part);
                pins.push(directory_handle(&dir, FILE_SHARE_READ)?);
            }
            self.children = pins;
            self.parent = parent.to_owned();
        }
        let path = path.as_path();
        let file = OpenOptions::new()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        if stamp(&file)? != expected {
            return Err(invalid("Changed since the scan"));
        }
        verify_name(&file, path)?;
        if file.metadata()?.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Read-only file",
            ));
        }
        Ok(Target {
            file,
            path: path.into(),
            stamp: expected,
        })
    }
}
impl Target {
    pub fn erase(self) -> io::Result<()> {
        let Target { file, path, .. } = self;
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: the exclusive handle is live, with a matching class and layout.
        unsafe {
            if SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                (&raw const disposition).cast(),
                size_of::<FILE_DISPOSITION_INFO>() as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        drop(file);
        match fs::symlink_metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
            Ok(_) => Err(io::Error::other("Deletion could not be confirmed")),
        }
    }
}
