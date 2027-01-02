//! Recovery copies of unsaved work, so an Android kill — or a crash — does not lose it.
//!
//! While the app runs, every open document with unsaved changes is copied, on a background thread
//! and at most every [`COPY_EVERY_SECS`], to `Recovery/<run>/<uid>.figcraft` with a small JSON
//! sidecar. A document that is saved again has its copy dropped (the work is on disk). When the app
//! opens again, [`pending`] lists the copies earlier runs left behind: the offer to restore one is
//! a fresh, uniquely named file — [`restore`] never overwrites anything that already exists, and
//! [`discard`] drops only the copy, never the file it came from.
//!
//! Each launch writes under its own [`run_id`] folder, so this run's copies are never mistaken for
//! a previous run's unsaved work.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use figcraft_doc::Document;
use figcraft_engine::Session;

/// How often a dirty document's recovery copy is refreshed, at most.
pub const COPY_EVERY_SECS: u64 = 10;

/// One document's recovery copy, left by a run that ended without saving it.
#[derive(Clone, Debug)]
pub struct RecoveryCopy {
    /// The run folder it came from.
    pub run: String,
    /// The document's uid.
    pub uid: u64,
    /// The document's name.
    pub name: String,
    /// The file the document came from, when it came from one (matched against Recents).
    pub source: Option<String>,
    /// The `.figcraft` copy.
    pub figcraft: PathBuf,
    /// The JSON sidecar.
    pub meta: PathBuf,
    /// When the copy was written (epoch seconds, from the sidecar's `when`); 0 when the sidecar
    /// is missing or unreadable.
    pub when: u64,
}

/// A document's copy that is due: what [`collect`] found and [`write_job`] writes.
struct Job {
    uid: u64,
    name: String,
    source: Option<String>,
    doc: Arc<Document>,
    fig: PathBuf,
    meta: PathBuf,
}

/// A unique id for this launch: a run's own copies live under `Recovery/<run>/`, so they are never
/// mistaken for an earlier run's unsaved work.
pub fn run_id() -> String {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("{}-{nanos}", std::process::id())
    })
    .clone()
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The recovery offer's explanation, in the UI language.
pub fn offer_text() -> String {
    crate::i18n::tr("VoidXStudio closed before some work was saved. Restore it as a new file?").to_string()
}

/// The delete confirmation's question, in the UI language. The dialog is Android's, but the text
/// lives here — like [`offer_text`] — so the i18n catalog scanner sees the key.
pub fn confirm_delete_text() -> String {
    crate::i18n::tr("Delete this copy?").to_string()
}

/// Write `bytes` to `path` atomically — a temp file renamed over it — creating the folder.
fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

fn is_fresh(fig: &Path, min_age_secs: u64) -> bool {
    std::fs::metadata(fig)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|mt| SystemTime::now().duration_since(mt).ok())
        .is_some_and(|age| age.as_secs() < min_age_secs)
}

/// The copies due now: every open, non-branch document that is dirty and whose copy is missing or
/// older than `min_age_secs`. Fast — nothing is serialized here. A document that is clean now has
/// its copy dropped (the work is saved), so a run that saves everything leaves nothing to offer.
fn collect(dir: &Path, run: &str, session: &Session, min_age_secs: u64) -> Vec<Job> {
    let run_dir = dir.join(run);
    let mut jobs = Vec::new();
    for d in &session.docs {
        if d.branch_of.is_some() {
            continue; // a branch tab is saved with its main file
        }
        let fig = run_dir.join(format!("{}.figcraft", d.uid));
        let meta = run_dir.join(format!("{}.json", d.uid));
        if !d.is_dirty() {
            let _ = std::fs::remove_file(&fig);
            let _ = std::fs::remove_file(&meta);
            continue;
        }
        if is_fresh(&fig, min_age_secs) {
            continue;
        }
        jobs.push(Job { uid: d.uid, name: d.doc.name.clone(), source: d.path.clone(), doc: d.document_itself().clone(), fig, meta });
    }
    jobs
}

/// Serialize + write one collected copy — the slow part, so it runs off the UI thread.
fn write_job(job: &Job) -> std::io::Result<()> {
    let bytes = figcraft_format::save_bytes(&job.doc, None).map_err(|e| std::io::Error::other(e.to_string()))?;
    atomic_write(&job.fig, &bytes)?;
    let sidecar = serde_json::json!({ "uid": job.uid, "name": job.name, "source": job.source, "when": now_secs() }).to_string();
    atomic_write(&job.meta, sidecar.as_bytes())
}

/// The UI-facing entry: copy every dirty document's work on a background thread, at most every
/// [`COPY_EVERY_SECS`]. The interface never waits on a write.
pub fn write_copies(dir: &Path, run: &str, session: &Session) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let Ok(mut last) = LAST.lock() else { return };
        if last.as_ref().is_some_and(|t| t.elapsed().as_secs() < COPY_EVERY_SECS) {
            return;
        }
        *last = Some(Instant::now());
    }
    let jobs = collect(dir, run, session, COPY_EVERY_SECS);
    if jobs.is_empty() {
        return;
    }
    std::thread::Builder::new()
        .name("recovery".into())
        .spawn(move || {
            for job in &jobs {
                let _ = write_job(job);
            }
        })
        .ok();
}

fn read_meta(meta: &Path) -> (u64, String, Option<String>, u64) {
    std::fs::read_to_string(meta)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .map(|v| {
            (
                v.get("uid").and_then(|u| u.as_u64()).unwrap_or(0),
                v.get("name").and_then(|n| n.as_str()).unwrap_or("design").to_string(),
                v.get("source").and_then(|s| s.as_str()).map(str::to_string),
                v.get("when").and_then(|w| w.as_u64()).unwrap_or(0),
            )
        })
        .unwrap_or((0, "design".to_string(), None, 0))
}

/// A copy's time as a local clock time ("08:31"): what the offer's row shows beside the name.
/// The conversion goes through chrono's local timezone (AGENTS.md: no hand-rolled calendar code).
pub fn format_when(when: u64) -> String {
    chrono::DateTime::from_timestamp(i64::try_from(when).unwrap_or(0), 0)
        .map_or_else(String::new, |d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
}

/// The copies left by earlier runs — every run folder except this one — by name.
pub fn pending(dir: &Path, run: &str) -> Vec<RecoveryCopy> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    for e in entries.flatten() {
        let run_dir = e.path();
        let Some(run_name) = run_dir.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        if !run_dir.is_dir() || run_name == run {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&run_dir) else { continue };
        for f in files.flatten() {
            let fig = f.path();
            if fig.extension().and_then(|e| e.to_str()) != Some("figcraft") {
                continue;
            }
            let stem = fig.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let meta = run_dir.join(format!("{stem}.json"));
            let (uid, name, source, when) = read_meta(&meta);
            out.push(RecoveryCopy { run: run_name.clone(), uid, name, source, figcraft: fig, meta, when });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Restore a copy as a fresh `.figcraft` under `target_dir`, named so it never overwrites a file
/// already there, then drop the recovery copy. Returns the new file's path.
pub fn restore(copy: &RecoveryCopy, target_dir: &Path) -> Result<PathBuf, String> {
    let bytes = std::fs::read(&copy.figcraft).map_err(|e| format!("{}: {e}", copy.figcraft.display()))?;
    std::fs::create_dir_all(target_dir).map_err(|e| e.to_string())?;
    let path = target_dir.join(format!("{}.figcraft", unique_stem(target_dir, &copy.name)));
    atomic_write(&path, &bytes).map_err(|e| e.to_string())?;
    discard(copy);
    Ok(path)
}

/// Drop a recovery copy and its sidecar — never the file it was copied from. Empties the run
/// folder once no copies are left in it.
pub fn discard(copy: &RecoveryCopy) {
    let _ = std::fs::remove_file(&copy.figcraft);
    let _ = std::fs::remove_file(&copy.meta);
    if let Some(parent) = copy.figcraft.parent() {
        let _ = std::fs::remove_dir(parent); // fails while the folder still holds something — fine
    }
}

/// A file stem under `dir` that no existing file uses: `name`, else `name_2`, `name_3`, …
fn unique_stem(dir: &Path, name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '_' || c == '-' { c } else { '_' }).collect();
    let clean = clean.trim().trim_matches('_');
    let clean = if clean.is_empty() { "design" } else { clean };
    if !dir.join(format!("{clean}.figcraft")).exists() {
        return clean.to_string();
    }
    let mut n = 2u32;
    loop {
        if !dir.join(format!("{clean}_{n}.figcraft")).exists() {
            return format!("{clean}_{n}");
        }
        n = n.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tmp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("figcraft-recovery-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A session with one document, made dirty by a real edit.
    fn dirty_session() -> Session {
        let mut s = Session::new();
        s.execute("frame.create", &json!({"x": 0, "y": 0, "width": 100, "height": 60})).unwrap();
        s
    }

    fn uid_of(s: &Session) -> u64 {
        s.docs.first().map(|d| d.uid).unwrap_or(0)
    }

    #[test]
    fn a_dirty_document_is_copied_and_writes_a_loadable_figcraft() {
        let dir = tmp("dirty");
        let s = dirty_session();
        assert!(s.docs.iter().any(|d| d.is_dirty()), "the test document is dirty");
        let jobs = collect(&dir, "run-a", &s, COPY_EVERY_SECS);
        assert_eq!(jobs.len(), 1, "one dirty document, one copy due");
        for job in &jobs {
            write_job(job).unwrap();
        }
        let fig = dir.join("run-a").join(format!("{}.figcraft", uid_of(&s)));
        let meta = dir.join("run-a").join(format!("{}.json", uid_of(&s)));
        assert!(fig.exists(), "the .figcraft copy is written");
        assert!(meta.exists(), "the sidecar is written");
        // The copy is a real, loadable .figcraft holding the edited document.
        let bytes = std::fs::read(&fig).unwrap();
        let (doc, _warnings) = figcraft_format::load_bytes(&bytes).unwrap();
        assert!(doc.nodes().any(|n| matches!(n.kind, figcraft_doc::NodeKind::Frame)), "the copy holds the edited frame");
    }

    #[test]
    fn a_fresh_copy_is_not_rewritten_and_a_clean_document_loses_its_copy() {
        let dir = tmp("throttle");
        let s = dirty_session();
        let uid = uid_of(&s);
        let jobs = collect(&dir, "run-a", &s, COPY_EVERY_SECS);
        assert_eq!(jobs.len(), 1);
        for job in &jobs {
            write_job(job).unwrap();
        }
        // The copy is moments old: it is not due again.
        assert!(collect(&dir, "run-a", &s, COPY_EVERY_SECS).is_empty(), "a fresh copy is left alone");
        assert!(dir.join("run-a").join(format!("{uid}.figcraft")).exists(), "the dirty document's copy is on disk");
        // A clean document is not copied, and a stale copy of it is dropped: the work is saved.
        let clean = Session::new();
        assert!(!clean.docs.iter().any(|d| d.is_dirty()), "a fresh document is clean");
        let cuid = uid_of(&clean);
        std::fs::write(dir.join("run-a").join(format!("{cuid}.figcraft")), b"x").unwrap();
        assert!(collect(&dir, "run-a", &clean, COPY_EVERY_SECS).is_empty(), "a clean document is not copied");
        assert!(!dir.join("run-a").join(format!("{cuid}.figcraft")).exists(), "its stale copy is dropped");
    }

    #[test]
    fn pending_lists_earlier_runs_and_never_the_current_one() {
        let dir = tmp("pending");
        let s = dirty_session();
        let uid = uid_of(&s);
        // This run's copy (run-a) and an earlier run's (run-old).
        for run in ["run-a", "run-old"] {
            let jobs = collect(&dir, run, &s, COPY_EVERY_SECS);
            for job in &jobs {
                write_job(job).unwrap();
            }
        }
        let listed = pending(&dir, "run-a");
        assert_eq!(listed.len(), 1, "only the earlier run's copy is pending");
        assert_eq!(listed[0].run, "run-old");
        assert_eq!(listed[0].uid, uid);
        assert!(listed[0].when > 0, "the sidecar's time is surfaced for the row");
    }

    #[test]
    fn format_when_renders_a_clock_time() {
        // The shape is all a test can assert: the clock time itself depends on the device's
        // timezone, and the conversion goes through chrono (AGENTS.md).
        let s = format_when(1_735_840_260);
        let (h, m) = s.split_once(':').unwrap_or(("?", "?"));
        assert_eq!(h.len(), 2, "{s} is not HH:MM");
        assert_eq!(m.len(), 2, "{s} is not HH:MM");
        assert!(h.parse::<u8>().is_ok() && m.parse::<u8>().is_ok(), "{s} is not HH:MM");
        assert_eq!(format_when(0).len(), 5, "the epoch still renders a clock time");
    }

    #[test]
    fn restore_makes_a_unique_copy_and_never_overwrites() {
        let dir = tmp("restore");
        let s = dirty_session();
        let jobs = collect(&dir, "run-old", &s, COPY_EVERY_SECS);
        for job in &jobs {
            write_job(job).unwrap();
        }
        // The copy belongs to the earlier run; this run is "run-now".
        let copy = pending(&dir, "run-now").remove(0);
        let target = tmp("restore-target");
        // A file with the same name already exists: the restore must not touch it.
        let name = copy.name.clone();
        std::fs::write(target.join(format!("{name}.figcraft")), b"existing").unwrap();
        let restored = restore(&copy, &target).unwrap();
        assert_ne!(restored, target.join(format!("{name}.figcraft")), "a fresh name, not the existing one");
        assert!(restored.exists(), "the restored copy exists");
        assert_eq!(std::fs::read(target.join(format!("{name}.figcraft"))).unwrap(), b"existing", "the original file is untouched");
        // The recovery copy is gone once restored.
        assert!(pending(&dir, "run-now").is_empty(), "the recovery copy was dropped");
    }

    #[test]
    fn discard_removes_only_the_copy() {
        let dir = tmp("discard");
        let target = tmp("discard-target");
        let s = dirty_session();
        let jobs = collect(&dir, "run-old", &s, COPY_EVERY_SECS);
        for job in &jobs {
            write_job(job).unwrap();
        }
        let copy = pending(&dir, "run-now").remove(0);
        let fig = copy.figcraft.clone();
        std::fs::write(target.join("original.figcraft"), b"keep").unwrap();
        discard(&copy);
        assert!(!fig.exists(), "the recovery copy is gone");
        assert_eq!(std::fs::read(target.join("original.figcraft")).unwrap(), b"keep", "the original file is untouched");
    }

    #[test]
    fn unique_stem_steps_past_existing_files() {
        let dir = tmp("stem");
        assert_eq!(unique_stem(&dir, "My Design"), "My Design");
        std::fs::write(dir.join("My Design.figcraft"), b"x").unwrap();
        assert_eq!(unique_stem(&dir, "My Design"), "My Design_2");
        std::fs::write(dir.join("My Design_2.figcraft"), b"x").unwrap();
        assert_eq!(unique_stem(&dir, "My Design"), "My Design_3");
        // An empty or punctuation-only name still gets a usable stem.
        assert_eq!(unique_stem(&dir, "///"), "design");
    }
}
