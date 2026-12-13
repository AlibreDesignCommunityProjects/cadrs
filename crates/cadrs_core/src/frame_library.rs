//! The person's own Frame profiles: sketches' sections saved as files, one folder per family
//! and one file per size (`<dir>/<family>/<size>.profile.ron`), listed in the Frame dialog after
//! the standard families as those are (a family, then its size).
//!
//! A Frame feature that uses one keeps a copy of the section ([`LibraryProfile`]), so the
//! document builds where the library isn't.

use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::{AtomicU32, Ordering};

use cadrs_kernel::Region;
use serde::{Deserialize, Serialize};

use crate::frame::LibraryProfile;
use crate::library::natural_cmp;

/// A profile file's extension.
pub const EXTENSION: &str = "profile.ron";

/// A family folder and its sizes, in natural order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Family {
    pub name: String,
    pub sizes: Vec<String>,
}

/// What a profile file holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ProfileFile {
    /// The section in its sketch's coordinates (mm), the path through its origin.
    regions: Vec<Region>,
}

/// `<data dir>/cadrs/profiles` for the current user, if the platform has a data dir.
pub fn default_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|d| d.data_dir().join("cadrs").join("profiles"))
}

/// The folder the app reads (`None`: [`default_dir`]); tests point it elsewhere.
static DIR: RwLock<Option<PathBuf>> = RwLock::new(None);
/// The families as last read from the folder.
static CACHE: RwLock<Option<Vec<Family>>> = RwLock::new(None);

/// Counts [`reload`]s, so a dialog listing the families knows to list them again.
static GENERATION: AtomicU32 = AtomicU32::new(0);

pub fn generation() -> u32 {
    GENERATION.load(Ordering::Relaxed)
}

/// The library's folder.
pub fn dir() -> Option<PathBuf> {
    DIR.read().ok().and_then(|d| d.clone()).or_else(default_dir)
}

/// Reads the library from `dir` from now on.
pub fn set_dir(dir: Option<PathBuf>) {
    if let Ok(mut d) = DIR.write() {
        *d = dir;
    }
    reload();
}

/// Reads the folder again on the next [`families`].
pub fn reload() {
    if let Ok(mut c) = CACHE.write() {
        *c = None;
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// The library's families (read once, until [`reload`]).
pub fn families() -> Vec<Family> {
    if let Some(f) = CACHE.read().ok().and_then(|c| c.clone()) {
        return f;
    }
    let f = dir().map(|d| families_in(&d)).unwrap_or_default();
    if let Ok(mut c) = CACHE.write() {
        *c = Some(f.clone());
    }
    f
}

/// The families in `dir`: its folders holding at least one profile file.
pub fn families_in(dir: &Path) -> Vec<Family> {
    let Ok(entries) = cadrs_fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Family> = entries
        .flatten()
        .filter(|e| cadrs_fs::is_dir(e.path()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let mut sizes: Vec<String> = cadrs_fs::read_dir(e.path())
                .ok()?
                .flatten()
                .filter_map(|f| {
                    f.file_name()
                        .to_string_lossy()
                        .strip_suffix(&format!(".{EXTENSION}"))
                        .map(str::to_string)
                })
                .collect();
            sizes.sort_by(|a, b| natural_cmp(a, b));
            (!sizes.is_empty()).then_some(Family { name, sizes })
        })
        .collect();
    out.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    out
}

/// A size's name in the cut list: "Box 50x30 Rail".
pub fn label(family: &str, size: &str) -> String {
    format!("{family} {size}")
}

/// A family's or size's name, trimmed, if it can be a file's name on every platform.
pub fn valid_name(name: &str) -> Option<&str> {
    let n = name.trim();
    let bad = |c: char| c.is_control() || "/\\:*?\"<>|".contains(c);
    (!n.is_empty() && !n.starts_with('.') && !n.ends_with('.') && !n.contains(bad)).then_some(n)
}

fn file(dir: &Path, family: &str, size: &str) -> PathBuf {
    dir.join(family).join(format!("{size}.{EXTENSION}"))
}

/// A size of the library as a Frame keeps it.
pub fn load(family: &str, size: &str) -> Option<LibraryProfile> {
    load_in(&dir()?, family, size)
}

pub fn load_in(dir: &Path, family: &str, size: &str) -> Option<LibraryProfile> {
    let text = cadrs_fs::read_to_string(file(dir, family, size)).ok()?;
    let f: ProfileFile = ron::from_str(&text).ok()?;
    Some(LibraryProfile {
        name: label(family, size),
        regions: f.regions,
        family: family.to_string(),
        size: size.to_string(),
    })
}

/// Whether the library has this size.
pub fn exists(family: &str, size: &str) -> bool {
    dir().is_some_and(|d| cadrs_fs::is_file(file(&d, family, size)))
}

/// Saves a section as `family`'s `size` (replacing one of that name) and reads the library again.
pub fn save(family: &str, size: &str, regions: Vec<Region>) -> Result<PathBuf, String> {
    let dir = dir().ok_or("This system has no folder for the profile library")?;
    let path = save_in(&dir, family, size, regions)?;
    reload();
    Ok(path)
}

pub fn save_in(
    dir: &Path,
    family: &str,
    size: &str,
    regions: Vec<Region>,
) -> Result<PathBuf, String> {
    let family = valid_name(family).ok_or("The family's name can't be a folder's name")?;
    let size = valid_name(size).ok_or("The size's name can't be a file's name")?;
    if regions.is_empty() {
        return Err("The sketch has no closed regions".into());
    }
    let path = file(dir, family, size);
    cadrs_fs::create_dir_all(dir.join(family)).map_err(|e| e.to_string())?;
    let text = ron::ser::to_string_pretty(&ProfileFile { regions }, Default::default())
        .map_err(|e| e.to_string())?;
    cadrs_fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}
