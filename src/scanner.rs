use crate::{
    cache::{Catalog, Format, Spec},
    logging::Log,
    safety::{self, Identity, Stamp},
};
use std::{
    collections::{BTreeSet, HashSet},
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
};

#[derive(Default)]
pub struct Progress {
    pub stop: AtomicBool,
    pub closing: AtomicBool,
    pub count: AtomicU64,
    pub operation: Mutex<String>,
    active_scan: Mutex<Option<(PathBuf, u64)>>,
}
impl Progress {
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || self.closing.load(Ordering::Relaxed)
    }
    pub fn label(&self, msg: impl Into<String>) {
        *self.operation.lock().unwrap_or_else(|e| e.into_inner()) = msg.into();
    }
    fn begin_cache(&self, path: &Path) {
        *self.active_scan.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((path.to_owned(), self.count.load(Ordering::Relaxed)));
    }
    fn end_cache(&self) {
        *self.active_scan.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    pub fn scanning_cache(&self) -> Option<(PathBuf, u64)> {
        let active = self.active_scan.lock().unwrap_or_else(|e| e.into_inner());
        let (path, initial) = active.as_ref()?;
        Some((
            path.clone(),
            self.count.load(Ordering::Relaxed).saturating_sub(*initial),
        ))
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub spec: Spec,
    pub id: Option<Identity>,
    pub snapshot: Arc<Vec<(PathBuf, Stamp)>>,
    pub rule: Option<Format>,
    pub blocked: Log,
    pub excluded: u64,
    pub folder_issues: u64,
    pub bytes: u64,
    pub logical: u64,
    pub files: u64,
    pub status: &'static str,
    pub note: String,
}
impl Row {
    pub fn new(spec: Spec) -> Self {
        Self {
            spec,
            id: None,
            snapshot: Arc::default(),
            rule: None,
            blocked: Log::default(),
            excluded: 0,
            folder_issues: 0,
            bytes: 0,
            logical: 0,
            files: 0,
            status: "Not scanned",
            note: String::new(),
        }
    }
    pub fn find(&self, p: &Path) -> Option<Stamp> {
        let index = self
            .snapshot
            .binary_search_by(|(name, _)| name.as_path().cmp(p))
            .ok()?;
        Some(self.snapshot[index].1)
    }
    pub fn ready(&self) -> bool {
        self.id.is_some()
            && self.rule.is_some()
            && !self.snapshot.is_empty()
            && self.status != "Cancelled"
    }
}

#[derive(Default)]
pub struct Scan {
    pub rows: Vec<Row>,
    pub log: Log,
    pub incomplete: bool,
}
impl Scan {
    pub fn eligible<'a>(
        &'a self,
        selection: Option<&'a HashSet<PathBuf>>,
    ) -> impl Iterator<Item = &'a Row> {
        self.rows
            .iter()
            .filter(move |r| r.ready() && selection.is_none_or(|s| s.contains(&r.spec.path)))
    }
    pub fn total(&self) -> u64 {
        self.rows
            .iter()
            .map(|r| r.bytes)
            .fold(0, u64::saturating_add)
    }
    pub fn logical(&self) -> u64 {
        self.rows
            .iter()
            .map(|r| r.logical)
            .fold(0, u64::saturating_add)
    }
    pub fn files(&self) -> u64 {
        self.rows.iter().map(|r| r.files).sum()
    }
}

// Never interpret a generic installation, backup or saves tree as a shader tree.
fn skip_subtree(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "saves"
            | "saved"
            | "save"
            | "savegames"
            | "savegame"
            | "save data"
            | "saved games"
            | "userdata"
            | "user data"
            | "backup"
            | "backups"
            | "profiles"
            | "config"
            | "settings"
            | "screenshots"
            | "drivers"
            | "bin"
            | "binaries"
            | "common"
            | "windows"
            | "documents"
            | "games"
            | "source"
            | ".git"
    )
}

fn shader_file(name: &str, spec: &Spec) -> bool {
    let name = name.to_ascii_lowercase();
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
    if [
        "save", "profile", "config", "backup", "settings", "user", "progress",
    ]
    .iter()
    .any(|p| stem.starts_with(p))
    {
        return false;
    }
    let hash = stem.len() >= 12 && stem.bytes().all(|c| c.is_ascii_hexdigit());
    match ext {
        "cache" | "shadercache" | "dxcache" | "vkcache" | "glcache" | "vulkan_cache"
        | "pipelinecache" | "upipelinecache" | "pso" | "dxvk-cache" | "foz" | "nvph" | "nvgl"
        | "nvcache" | "dxc" | "parc" | "vkc" => true,
        "spv" | "shader" => hash,
        "dxcache-wal" | "dxcache-shm" | "val" | "lock" => spec.provider() == "Microsoft",
        "bin" | "toc" | "idx" | "blob" | "dat" | "db" | "pack" => {
            (!spec.custom() && matches!(ext, "idx" | "toc" | "bin"))
                || hash
                || stem.contains("shader")
                || stem.contains("pipeline")
                || stem.contains("cache")
        }
        "" => hash,
        _ => false,
    }
}

pub enum Visit<'a> {
    File(&'a Path),
    Skip(&'a Path, &'a str),
    Folder(&'a Path, &'a str),
    Issue(&'a Path, io::Error),
}

// Recursion is bounded and each directory is pinned until its children close.
pub fn walk(
    dir: &Path,
    spec: &Spec,
    depth: u8,
    progress: &Progress,
    visit: &mut impl FnMut(Visit<'_>),
) {
    if progress.stopped() {
        return;
    }
    if depth > 48 {
        visit(Visit::Issue(dir, safety::invalid("Nesting limit reached")));
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(x) => x,
        Err(e) => {
            visit(Visit::Issue(dir, e));
            return;
        }
    };
    for entry in entries {
        if progress.stopped() {
            break;
        }
        progress.count.fetch_add(1, Ordering::Relaxed);
        let ent = match entry {
            Ok(e) => e,
            Err(e) => {
                visit(Visit::Issue(dir, e));
                continue;
            }
        };
        let path = ent.path();
        let file_name = ent.file_name();
        let Some(name) = file_name.to_str().filter(|n| safety::regular_name(n)) else {
            visit(Visit::Skip(&path, "Ambiguous name"));
            continue;
        };
        let meta = match ent.metadata() {
            Ok(m) => m,
            Err(e) => {
                visit(Visit::Issue(&path, e));
                continue;
            }
        };
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            visit(if meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
                Visit::Folder(&path, "Directory reparse point")
            } else {
                Visit::Skip(&path, "File reparse point")
            });
            continue;
        }
        if meta.is_dir() {
            if skip_subtree(name) {
                visit(Visit::Folder(&path, "Protected subfolder"));
                continue;
            }
            match safety::pin_dir(&path) {
                Ok(_guard) => walk(&path, spec, depth + 1, progress, visit),
                Err(e) => visit(Visit::Issue(&path, e)),
            }
        } else if meta.is_file() && shader_file(name, spec) {
            visit(Visit::File(&path));
        } else {
            visit(Visit::Skip(&path, "Unrecognized or protected file"));
        }
    }
}

pub fn scan(catalog: &Catalog, specs: Vec<Spec>, progress: &Progress, measure: bool) -> Scan {
    let mut out = Scan::default();
    let mut ids = HashSet::new();
    let mut paths = BTreeSet::<PathBuf>::new();
    for spec in specs {
        if progress.stopped() {
            out.incomplete = true;
            break;
        }
        progress.label(format!("Scanning {}", spec.name));
        let mut row = Row::new(spec);
        row.rule = catalog.rule(&row.spec);
        let path = &row.spec.path;
        let custom = row.spec.custom();
        let guard = match safety::validate(path, custom) {
            Ok(g) => g,
            Err(e) if e.kind() == io::ErrorKind::NotFound && !custom => continue,
            Err(e) => {
                row.status = match e.kind() {
                    io::ErrorKind::NotFound => "Missing",
                    io::ErrorKind::PermissionDenied => "No access",
                    _ => "Blocked",
                };
                row.note = e.to_string();
                out.log.add(path, e);
                out.incomplete = true;
                out.rows.push(row);
                continue;
            }
        };
        let key = safety::key(path);
        if ids.contains(&guard.id)
            || key.ancestors().any(|p| paths.contains(p))
            || paths
                .range(key.clone()..)
                .next()
                .is_some_and(|p| p.starts_with(&key))
        {
            if custom {
                row.status = "Overlap";
                row.note = "Already covered by another cache folder".into();
                out.log.add(path, &row.note);
                out.rows.push(row);
            }
            continue;
        }
        ids.insert(guard.id);
        paths.insert(key);
        row.id = Some(guard.id);
        if measure {
            progress.begin_cache(path);
            let mut errors = 0u64;
            let map = Arc::make_mut(&mut row.snapshot);
            walk(path, &row.spec, 0, progress, &mut |event| {
                let (p, why, folder) = match event {
                    Visit::File(p) => {
                        let Ok(relative) = p.strip_prefix(path) else {
                            return;
                        };
                        if row.rule.is_some_and(|rule| !rule.accepts(relative)) {
                            (p, "Not a verified shader filename".to_owned(), false)
                        } else {
                            match safety::inspect(p) {
                                Ok(stamp) => {
                                    row.files += 1;
                                    row.bytes = row.bytes.saturating_add(stamp.allocation);
                                    row.logical = row.logical.saturating_add(stamp.bytes);
                                    if row.rule.is_some() {
                                        map.push((relative.to_path_buf(), stamp));
                                    }
                                    return;
                                }
                                Err(e) => {
                                    if e.kind() != io::ErrorKind::InvalidInput {
                                        errors += 1;
                                    }
                                    (p, e.to_string(), false)
                                }
                            }
                        }
                    }
                    Visit::Skip(p, reason) => (p, reason.into(), false),
                    Visit::Folder(p, reason) => (p, reason.into(), true),
                    Visit::Issue(p, e) => {
                        errors += 1;
                        (p, e.to_string(), true)
                    }
                };
                if folder {
                    row.folder_issues += 1;
                } else {
                    row.excluded += 1;
                }
                out.log.add(p, &why);
                if row.rule.is_some() {
                    row.blocked.add(p, &why);
                }
            });
            if !progress.stopped() {
                map.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            }
            row.status = if progress.stopped() {
                "Cancelled"
            } else if row.rule.is_none() {
                "Scan only"
            } else if errors > 0 {
                "Partial"
            } else if row.files > 0 {
                "Ready"
            } else if row.excluded + row.folder_issues > 0 {
                "Protected"
            } else {
                "Empty"
            };
            if row.rule.is_none() {
                row.note = "Deletion is limited to verified Direct3D and NVIDIA folders. ".into();
            }
            if row.excluded + row.folder_issues > 0 {
                row.note.push_str(&format!(
                    "{} skipped files, {} folder issues, {errors} errors",
                    row.excluded, row.folder_issues
                ));
            }
            if errors > 0 || progress.stopped() {
                out.incomplete = true;
            }
            progress.end_cache();
        }
        out.rows.push(row);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_counts_only_entries_in_the_active_cache() {
        let progress = Progress::default();
        assert!(progress.scanning_cache().is_none());
        let first = Path::new("first");
        let second = Path::new("second");
        progress.count.store(11, Ordering::Relaxed);
        progress.begin_cache(first);
        assert_eq!(progress.scanning_cache(), Some((first.into(), 0)));
        progress.count.fetch_add(4, Ordering::Relaxed);
        assert_eq!(progress.scanning_cache(), Some((first.into(), 4)));
        progress.end_cache();
        assert!(progress.scanning_cache().is_none());
        progress.begin_cache(second);
        assert_eq!(progress.scanning_cache(), Some((second.into(), 0)));
    }
}
