//! VoidXStudio projects: one `.vxs` container (ZIP) holds the whole project.
//!
//! The archive is versioned by `vxs.json`: format tag, format version, project name and the file
//! list (kind, name, world-space position). The files themselves live at `files/<id>.figcraft`
//! (visual designs), `files/<id>.logic.json` (node graphs) and `assets/...`; the project
//! thumbnail is `thumbnail.png`. Every write is atomic (a staging file synced and renamed over
//! the destination) so an interrupted save never leaves a half-written project.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::logic::LogicGraph;

/// The extension of a saved project container.
pub const VXS_EXT: &str = ".vxs";
/// The format tag written to `vxs.json`.
pub const VXS_FORMAT: &str = "voidx-project";
/// The current project format version.
pub const VXS_VERSION: u32 = 1;

const MANIFEST: &str = "vxs.json";
const THUMBNAIL: &str = "thumbnail.png";
const MAX_MEMBER: u64 = 512 << 20;
const MAX_MANIFEST: u64 = 8 << 20;

/// The kind of a project file. There are four: Main (unique entry point), UI (visual designs),
/// Engine (app logic) and Network (connections and data).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    /// Entry point of the app. Exactly one per project.
    Main,
    /// A visual group: the `.figcraft` document of the design.
    #[default]
    Ui,
    /// A logic group: app logic.
    Engine,
    /// Network and data connections.
    Network,
}

impl FileKind {
    /// Every creatable kind, in display order.
    pub const ALL: [FileKind; 4] = [FileKind::Main, FileKind::Ui, FileKind::Engine, FileKind::Network];

    /// Stable identifier (manifest, icon selection, tests).
    pub fn id(self) -> &'static str {
        match self {
            FileKind::Main => "main",
            FileKind::Ui => "ui",
            FileKind::Engine => "engine",
            FileKind::Network => "network",
        }
    }

    /// The short badge name shown on a World Space card.
    pub fn badge(self) -> &'static str {
        self.id()
    }

    /// Human name of the kind.
    pub fn label(self) -> &'static str {
        match self {
            FileKind::Main => "Main",
            FileKind::Ui => "UI",
            FileKind::Engine => "Engine",
            FileKind::Network => "Network",
        }
    }

    /// One-line description shown in the Add overlay.
    pub fn description(self) -> &'static str {
        match self {
            FileKind::Main => crate::i18n::tr("Start of the app"),
            FileKind::Ui => crate::i18n::tr("Visual interface"),
            FileKind::Engine => crate::i18n::tr("App logic"),
            FileKind::Network => crate::i18n::tr("Connections and data"),
        }
    }

    /// Whether only one file of this kind may exist in a project (Main).
    pub fn unique(self) -> bool {
        matches!(self, FileKind::Main)
    }

    /// Whether the file opens in the current FigCraft vector editor (UI); the rest open in the
    /// node editor.
    pub fn opens_figcraft(self) -> bool {
        matches!(self, FileKind::Ui)
    }

    /// Default file name suggested when adding a file of this kind.
    pub fn default_name(self) -> &'static str {
        self.id()
    }
}

/// One file of a project: kind, display name, world-space position and its contents.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProjectFile {
    /// Stable identifier inside the archive (`f1`, `f2`…).
    pub id: String,
    /// Display name, shown on the card pill and in the Workspace header.
    pub name: String,
    pub kind: FileKind,
    /// Position in World Space (logical units, offset from the canvas centre).
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    /// The IR node graph of a logic file (Main / Engine / Network), persisted as
    /// `files/<id>.logic.json`.
    #[serde(skip)]
    pub logic: Option<LogicGraph>,
    /// The `.figcraft` bytes of a UI file, persisted as `files/<id>.figcraft`.
    #[serde(skip)]
    pub visual: Option<Vec<u8>>,
}

/// A VoidXStudio project, loaded in memory.
#[derive(Clone, Debug, Default)]
pub struct Project {
    pub name: String,
    pub files: Vec<ProjectFile>,
    /// Extra project assets stored under `assets/<name>`.
    pub assets: BTreeMap<String, Vec<u8>>,
    /// Project thumbnail PNG (`thumbnail.png`).
    pub thumbnail: Option<Vec<u8>>,
}

/// The manifest stored as `vxs.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    name: String,
    #[serde(default)]
    files: Vec<ProjectFile>,
    #[serde(default)]
    assets: Vec<String>,
}

/// Lightweight description of a saved project for the Home list.
#[derive(Clone, Debug)]
pub struct ProjectSummary {
    pub path: PathBuf,
    pub name: String,
    pub modified: u64,
    pub thumbnail: Option<Vec<u8>>,
    pub file_count: usize,
}

/// A fresh project with no files yet.
pub fn new_project(name: &str) -> Project {
    Project { name: clean_display_name(name), ..Project::default() }
}

/// Trim and bound a project's display name.
pub fn clean_display_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return crate::i18n::tr("Untitled project").to_string();
    }
    trimmed.chars().take(80).collect()
}

impl Project {
    /// Whether a file of `kind` can still be added (Main is unique).
    pub fn can_add(&self, kind: FileKind) -> bool {
        !kind.unique() || !self.files.iter().any(|f| f.kind == kind)
    }

    /// Find a file by id.
    pub fn file(&self, id: &str) -> Option<&ProjectFile> {
        self.files.iter().find(|f| f.id == id)
    }

    /// Find a file by id, mutably.
    pub fn file_mut(&mut self, id: &str) -> Option<&mut ProjectFile> {
        self.files.iter_mut().find(|f| f.id == id)
    }

    /// Add a file of `kind` named `name` at World Space position `(x, y)`.
    ///
    /// The name is sanitized and made unique inside the project; Main is refused when one
    /// already exists. Returns the new file's stable id.
    pub fn add_file(&mut self, kind: FileKind, name: &str, x: f32, y: f32) -> Result<String, String> {
        if !self.can_add(kind) {
            return Err(crate::i18n::tr("This project already has a Main file.").to_string());
        }
        let base = sanitize_name(name);
        let mut unique = base.clone();
        let mut n = 2u32;
        while self.files.iter().any(|f| f.name.eq_ignore_ascii_case(&unique)) {
            unique = format!("{base}_{n}");
            n += 1;
        }
        let next = self.files.iter().filter_map(|f| f.id.strip_prefix('f')).filter_map(|s| s.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        let id = format!("f{next}");
        self.files.push(ProjectFile { id: id.clone(), name: unique, kind, x, y, logic: None, visual: None });
        Ok(id)
    }

    /// Remove a file by id.
    pub fn remove_file(&mut self, id: &str) -> bool {
        let before = self.files.len();
        self.files.retain(|f| f.id != id);
        self.files.len() != before
    }

    /// Put a removed file back as it was — its nodes and design with it — so a delete can be
    /// undone. An id or name taken in the meantime gets the file a fresh one, so the project
    /// stays consistent.
    pub fn restore_file(&mut self, file: ProjectFile) {
        let mut file = file;
        let taken_id = self.files.iter().any(|f| f.id == file.id);
        let taken_name = self.files.iter().any(|f| f.name.eq_ignore_ascii_case(&file.name));
        if taken_id || taken_name {
            let next = self.files.iter().filter_map(|f| f.id.strip_prefix('f')).filter_map(|s| s.parse::<u32>().ok()).max().unwrap_or(0) + 1;
            if taken_id {
                file.id = format!("f{next}");
            }
            if taken_name {
                let mut unique = file.name.clone();
                let mut n = 2u32;
                while self.files.iter().any(|f| f.name.eq_ignore_ascii_case(&unique)) {
                    unique = format!("{}_{n}", file.name);
                    n += 1;
                }
                file.name = unique;
            }
        }
        self.files.push(file);
    }

    /// Replace a UI file's `.figcraft` bytes.
    pub fn set_visual(&mut self, id: &str, bytes: Vec<u8>) -> bool {
        match self.file_mut(id) {
            Some(f) => {
                f.visual = Some(bytes);
                true
            }
            None => false,
        }
    }

    /// Replace a logic file's node graph.
    pub fn set_logic(&mut self, id: &str, logic: LogicGraph) -> bool {
        match self.file_mut(id) {
            Some(f) => {
                f.logic = Some(logic);
                true
            }
            None => false,
        }
    }
}

/// Sanitize a file name for display and identifiers: letters, digits, `_` and `-` are kept, and
/// every other character (spaces and punctuation alike) becomes a `_`; never empty.
pub fn sanitize_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').trim_matches('-').to_string();
    if out.is_empty() { "file".to_string() } else { out.chars().take(48).collect() }
}

/// A safe `.vxs` path stem for a project display name.
pub fn file_stem(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
        } else if c.is_whitespace() {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').trim_matches('-').to_string();
    let limited: String = out.chars().take(64).collect();
    if limited.is_empty() { "proyecto".to_string() } else { limited }
}

/// A path for a new project named `name` in `dir` that does not overwrite an existing project.
pub fn unique_project_path(dir: &Path, name: &str) -> PathBuf {
    let stem = file_stem(name);
    let first = dir.join(format!("{stem}{VXS_EXT}"));
    if !first.exists() {
        return first;
    }
    let mut n = 2u32;
    loop {
        let candidate = dir.join(format!("{stem}_{n}{VXS_EXT}"));
        if !candidate.exists() {
            return candidate;
        }
        n = n.saturating_add(1);
    }
}

/// Encode a project as `.vxs` bytes.
pub fn to_bytes(project: &Project) -> Result<Vec<u8>, String> {
    for name in project.assets.keys() {
        if !valid_asset_name(name) {
            return Err(format!("invalid asset name `{name}`"));
        }
    }
    let manifest = Manifest {
        format: VXS_FORMAT.to_string(),
        version: VXS_VERSION,
        name: project.name.clone(),
        files: project.files.clone(),
        assets: project.assets.keys().cloned().collect(),
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| format!("{MANIFEST}: {e}"))?;
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file(MANIFEST, opts).map_err(|e| e.to_string())?;
        zip.write_all(&manifest_json).map_err(|e| e.to_string())?;
        for file in &project.files {
            if let Some(visual) = &file.visual {
                zip.start_file(format!("files/{}.figcraft", file.id), opts).map_err(|e| e.to_string())?;
                zip.write_all(visual).map_err(|e| e.to_string())?;
            }
            if let Some(logic) = &file.logic {
                let json = serde_json::to_vec_pretty(logic).map_err(|e| format!("{}: {e}", file.id))?;
                zip.start_file(format!("files/{}.logic.json", file.id), opts).map_err(|e| e.to_string())?;
                zip.write_all(&json).map_err(|e| e.to_string())?;
            }
        }
        for (name, bytes) in &project.assets {
            zip.start_file(format!("assets/{name}"), opts).map_err(|e| e.to_string())?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        if let Some(thumb) = &project.thumbnail {
            zip.start_file(THUMBNAIL, opts).map_err(|e| e.to_string())?;
            zip.write_all(thumb).map_err(|e| e.to_string())?;
        }
        zip.finish().map_err(|e| e.to_string())?;
    }
    Ok(buf.into_inner())
}

fn valid_asset_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('/') && !name.contains('\\') && name.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Read entry `index` bounded so a malicious zip can't exhaust memory.
fn read_entry<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>, index: usize, limit: u64) -> Result<Vec<u8>, String> {
    let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
    let name = entry.name().to_string();
    if entry.size() > limit {
        return Err(format!("{name} is too large"));
    }
    let mut data = Vec::new();
    entry.by_ref().take(limit.saturating_add(1)).read_to_end(&mut data).map_err(|e| e.to_string())?;
    if data.len() as u64 > limit {
        return Err(format!("{name} is too large"));
    }
    Ok(data)
}

/// Decode `.vxs` bytes into a project.
pub fn from_bytes(bytes: &[u8]) -> Result<Project, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a .vxs archive: {e}"))?;
    let mut manifest_bytes = None;
    let mut visuals: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut logics: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut assets_raw: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut thumbnail = None;
    let mut seen = BTreeSet::new();
    for i in 0..zip.len() {
        let name = zip.by_index(i).map_err(|e| e.to_string())?.name().to_string();
        if !seen.insert(name.clone()) {
            return Err(format!("duplicate entry `{name}` in project"));
        }
        if name == MANIFEST {
            manifest_bytes = Some(read_entry(&mut zip, i, MAX_MANIFEST)?);
        } else if name == THUMBNAIL {
            thumbnail = Some(read_entry(&mut zip, i, MAX_MEMBER)?);
        } else if let Some(rest) = name.strip_prefix("files/") {
            if let Some(id) = rest.strip_suffix(".figcraft") {
                visuals.insert(id.to_string(), read_entry(&mut zip, i, MAX_MEMBER)?);
            } else if let Some(id) = rest.strip_suffix(".logic.json") {
                logics.insert(id.to_string(), read_entry(&mut zip, i, MAX_MEMBER)?);
            }
        } else if let Some(rest) = name.strip_prefix("assets/") {
            if !valid_asset_name(rest) {
                return Err(format!("invalid asset path `{name}`"));
            }
            assets_raw.insert(rest.to_string(), read_entry(&mut zip, i, MAX_MEMBER)?);
        }
    }
    let manifest_bytes = manifest_bytes.ok_or_else(|| "the project has no vxs.json".to_string())?;
    let manifest: Manifest = serde_json::from_slice(&manifest_bytes).map_err(|e| format!("vxs.json: {e}"))?;
    if manifest.format != VXS_FORMAT {
        return Err(format!("not a VoidXStudio project (format `{}`)", manifest.format));
    }
    if manifest.version > VXS_VERSION {
        return Err(crate::i18n::trf(
            "This project was made with a newer app version (format {version}).",
            &[("version", &manifest.version.to_string())],
        ));
    }
    if manifest.version == 0 {
        return Err("invalid project format version 0".to_string());
    }
    let mut ids = BTreeSet::new();
    let mut project = Project { name: manifest.name, files: manifest.files, assets: BTreeMap::new(), thumbnail };
    if project.name.trim().is_empty() {
        project.name = crate::i18n::tr("Untitled project").to_string();
    }
    for file in &mut project.files {
        if file.id.is_empty() || !ids.insert(file.id.clone()) {
            return Err(format!("invalid or duplicate file id `{}`", file.id));
        }
        file.visual = visuals.remove(&file.id);
        if let Some(raw) = logics.remove(&file.id) {
            let graph: LogicGraph = serde_json::from_slice(&raw).map_err(|e| format!("files/{}.logic.json: {e}", file.id))?;
            file.logic = Some(graph);
        }
    }
    for name in &manifest.assets {
        if let Some(data) = assets_raw.remove(name) {
            project.assets.insert(name.clone(), data);
        }
    }
    Ok(project)
}

/// Read only the manifest and thumbnail of a `.vxs` file (for lists).
fn read_summary(path: &Path) -> Result<ProjectSummary, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).map_err(|e| e.to_string())?;
    let mut manifest = None;
    let mut thumbnail = None;
    for i in 0..zip.len() {
        let name = zip.by_index(i).map_err(|e| e.to_string())?.name().to_string();
        if name == MANIFEST {
            manifest = Some(read_entry(&mut zip, i, MAX_MANIFEST)?);
        } else if name == THUMBNAIL {
            thumbnail = Some(read_entry(&mut zip, i, MAX_MEMBER)?);
        }
    }
    let manifest: Manifest = serde_json::from_slice(&manifest.ok_or_else(|| "missing vxs.json".to_string())?).map_err(|e| e.to_string())?;
    if manifest.format != VXS_FORMAT || manifest.version == 0 || manifest.version > VXS_VERSION {
        return Err("unsupported project format".to_string());
    }
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let name = if manifest.name.trim().is_empty() { crate::i18n::tr("Untitled project").to_string() } else { manifest.name };
    Ok(ProjectSummary { path: path.to_path_buf(), name, modified, thumbnail, file_count: manifest.files.len() })
}

/// List the `.vxs` projects in `dir`, newest first. Unreadable files are skipped.
pub fn list_projects(dir: &Path) -> Vec<ProjectSummary> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<ProjectSummary> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("vxs")))
        .filter_map(|p| read_summary(&p).ok())
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// Save a project atomically to `path`.
pub fn save_to_path(path: &Path, project: &Project) -> Result<(), String> {
    let bytes = to_bytes(project)?;
    write_atomic(path, &bytes)
}

/// Load a project from `path`.
pub fn load_from_path(path: &Path) -> Result<Project, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    from_bytes(&bytes)
}

/// Write `bytes` through a unique sibling staging file that is fsynced and renamed over `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    static STAGING: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let mut written = false;
    for _ in 0..4 {
        let mut name = path.as_os_str().to_os_string();
        name.push(format!(".tmp-{}-{}", std::process::id(), STAGING.fetch_add(1, Ordering::Relaxed)));
        let staging = PathBuf::from(&name);
        let open = std::fs::OpenOptions::new().write(true).create_new(true).open(&staging);
        let mut file = match open {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", staging.display())),
        };
        let result = file.write_all(bytes).and_then(|()| file.sync_all()).and_then(|()| {
            drop(file);
            replace_file(&staging, path)
        });
        if let Err(e) = result {
            let _ = std::fs::remove_file(&staging);
            return Err(format!("{}: {e}", path.display()));
        }
        written = true;
        break;
    }
    if !written {
        return Err(format!("couldn't create a staging file next to {}", path.display()));
    }
    // Best effort: make the rename itself durable.
    #[cfg(unix)]
    if let Ok(dir) = std::fs::File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn replace_file(staging: &Path, path: &Path) -> std::io::Result<()> {
    match std::fs::rename(staging, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            // Windows doesn't replace an existing file with rename; remove and retry there.
            #[cfg(windows)]
            if path.exists() {
                std::fs::remove_file(path)?;
                return std::fs::rename(staging, path);
            }
            Err(e)
        }
    }
}
