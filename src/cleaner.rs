use crate::{
    cache::Catalog,
    logging::Report,
    safety,
    scanner::{Progress, Row},
};
use std::{io, path::Path, time::Instant};

fn failure(report: &mut Report, path: &Path, e: io::Error) {
    if matches!(e.raw_os_error(), Some(32 | 33))
        || matches!(
            e.kind(),
            io::ErrorKind::InvalidInput | io::ErrorKind::NotFound
        )
    {
        report.skipped += 1;
    } else {
        report.failed += 1;
    }
    report.log.add(path, e);
}

// Open a database and its journals exclusively before changing any of them.
// Keep all handles live until every file has passed the scan snapshot check.
fn delete_family(
    approved: &mut safety::Authorized<'_>,
    path: &Path,
    row: &Row,
    report: &mut Report,
    progress: &Progress,
) {
    let root = &row.spec.path;
    let lookup = |p: &Path| row.find(p);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let companions: &[&str] = match (row.spec.provider(), ext.as_str()) {
        ("Microsoft", "dxcache") => &["dxcache-wal", "dxcache-shm"],
        ("Microsoft", "idx") => &["val", "lock"],
        ("NVIDIA", "bin") => &["toc"],
        ("Microsoft", "dxcache-wal" | "dxcache-shm" | "val" | "lock") | ("NVIDIA", "toc") => {
            let parent = match ext.as_str() {
                "toc" => "bin",
                "val" | "lock" => "idx",
                _ => "dxcache",
            };
            if lookup(&path.with_extension(parent)).is_none() {
                report.skipped += 1;
                report
                    .log
                    .add(&root.join(path), "No matching cache data file");
            }
            return;
        }
        _ => &[],
    };
    let mut members = vec![path.to_path_buf()];
    members.extend(companions.iter().map(|ext| path.with_extension(ext)));
    let mut ready = Vec::new();
    let count = members.iter().filter(|p| lookup(p).is_some()).count() as u64;
    for p in &members {
        let Some(stamp) = lookup(p) else {
            if p != path
                && matches!(std::fs::symlink_metadata(root.join(p)),Err(e) if e.kind()==io::ErrorKind::NotFound)
            {
                continue;
            }
            report.skipped += count;
            report.log.add(
                &root.join(p),
                "New or unreadable companion. Cache group preserved.",
            );
            return;
        };
        match approved.prepare(p, stamp) {
            Ok(target) => ready.push((p, target)),
            Err(e) => {
                failure(report, &root.join(p), e);
                report.skipped += count.saturating_sub(1);
                return;
            }
        }
    }
    if progress.stopped() {
        return;
    }
    for (i, (p, target)) in ready.into_iter().enumerate() {
        let stamp = target.stamp;
        match target.erase() {
            Ok(()) => {
                report.deleted += 1;
                report.recovered += stamp.allocation;
                report.logical += stamp.bytes;
            }
            Err(e) => {
                failure(report, &root.join(p), e);
                report.skipped += count.saturating_sub(i as u64 + 1);
                return;
            }
        }
    }
}

pub fn clean(catalog: &Catalog, rows: &[Row], progress: &Progress) -> Report {
    let start = Instant::now();
    let mut report = Report::default();
    let mut seen: Vec<&Path> = Vec::new();
    for row in rows {
        if progress.stopped() {
            break;
        }
        let path = &row.spec.path;
        if !row.ready() || seen.iter().any(|p| safety::overlaps(p, path)) {
            report
                .log
                .add(path, "Scan-only, empty or duplicate selection");
            continue;
        }
        let mut approved = match safety::authorize(catalog, row) {
            Ok(pin) => pin,
            Err(e) => {
                report.log.add(path, e);
                report.skipped += row.files;
                continue;
            }
        };
        seen.push(path);
        progress.label(format!("Cleaning {}", row.spec.name));
        report.skipped += row.excluded;
        report.folders += row.folder_issues;
        report.log.merge(&row.blocked);
        // Never enumerate a second, possibly different, set of deletion targets.
        for (relative, _) in row.snapshot.iter() {
            if progress.stopped() {
                break;
            }
            progress
                .count
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            delete_family(&mut approved, relative, row, &mut report, progress);
        }
    }
    report.cancelled = progress.stopped();
    report.elapsed = start.elapsed();
    report
}
