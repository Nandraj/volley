//! Folder scanning and no-repeat random file selection.
use rand::seq::SliceRandom;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanOpts {
    pub dir: String,
    #[serde(default)]
    pub recursive: bool,
    /// Without the dot, case-insensitive. Empty means every file.
    #[serde(default)]
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ScanError {
    #[error("The folder path is empty.")]
    NoPath,
    #[error("The folder does not exist: {0}")]
    Missing(String),
    #[error("This path is not a folder: {0}")]
    NotADirectory(String),
    #[error("The folder cannot be read: {0}")]
    Unreadable(String),
    #[error("No matching files were found in {0}.")]
    Empty(String),
}

pub fn scan(o: &ScanOpts) -> Result<Vec<FileInfo>, ScanError> {
    if o.dir.trim().is_empty() {
        return Err(ScanError::NoPath);
    }
    let root = PathBuf::from(&o.dir);
    if !root.exists() {
        return Err(ScanError::Missing(o.dir.clone()));
    }
    if !root.is_dir() {
        return Err(ScanError::NotADirectory(o.dir.clone()));
    }
    std::fs::read_dir(&root).map_err(|e| ScanError::Unreadable(format!("{}: {e}", o.dir)))?;
    let exts: Vec<String> = o.extensions.iter().map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase()).filter(|e| !e.is_empty()).collect();
    let mut w = walkdir::WalkDir::new(&root).follow_links(false);
    if !o.recursive {
        w = w.max_depth(1);
    }
    let mut out = Vec::new();
    for e in w.into_iter().filter_map(|e| e.ok()) {
        if !e.file_type().is_file() {
            continue;
        }
        let ok = exts.is_empty() || e.path().extension().map_or(false, |x| exts.contains(&x.to_string_lossy().to_ascii_lowercase()));
        if !ok {
            continue;
        }
        if let Ok(m) = e.metadata() {
            out.push(FileInfo { path: e.path().to_path_buf(), size: m.len() });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    if out.is_empty() {
        return Err(ScanError::Empty(o.dir.clone()));
    }
    Ok(out)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Shortage {
    pub found: u64,
    pub needed: u64,
    pub per_call: u64,
    pub total_calls: u64,
    /// Calls possible without repeating a file.
    pub max_calls: u64,
}

pub fn shortage(found: u64, total_calls: u64, per_call: u64) -> Option<Shortage> {
    let needed = total_calls * per_call;
    (found < needed).then(|| Shortage { found, needed, per_call, total_calls, max_calls: found / per_call.max(1) })
}

/// Deterministic selection: shuffle the list, then take in order; reshuffle after each full pass (if repeating).
pub struct FilePlan {
    files: Arc<Vec<FileInfo>>,
    per_call: usize,
    seed: u64,
    perms: Mutex<Vec<Arc<Vec<u32>>>>,
}

impl FilePlan {
    pub fn new(files: Vec<FileInfo>, per_call: usize, seed: u64) -> Self {
        FilePlan { files: Arc::new(files), per_call: per_call.max(1), seed, perms: Mutex::new(vec![]) }
    }
    pub fn seed(&self) -> u64 {
        self.seed
    }
    fn perm(&self, pass: usize) -> Arc<Vec<u32>> {
        let mut p = self.perms.lock().unwrap();
        while p.len() <= pass {
            let mut v: Vec<u32> = (0..self.files.len() as u32).collect();
            let mut rng = rand::rngs::StdRng::seed_from_u64(self.seed.wrapping_add(p.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            v.shuffle(&mut rng);
            p.push(Arc::new(v));
        }
        p[pass].clone()
    }
    pub fn files_for_call(&self, idx: u64) -> Vec<FileInfo> {
        let f = self.files.len() as u64;
        (0..self.per_call as u64)
            .map(|j| {
                let k = idx * self.per_call as u64 + j;
                let (pass, pos) = ((k / f) as usize, (k % f) as usize);
                self.files[self.perm(pass)[pos] as usize].clone()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mk(n: usize) -> Vec<FileInfo> {
        (0..n).map(|i| FileInfo { path: format!("/f/{i}").into(), size: i as u64 }).collect()
    }
    #[test]
    fn no_repeats_within_a_pass_and_reproducible() {
        let p = FilePlan::new(mk(100), 2, 42);
        let mut seen = std::collections::HashSet::new();
        for i in 0..50 {
            for f in p.files_for_call(i) {
                assert!(seen.insert(f.path.clone()), "repeat {:?}", f.path);
            }
        }
        assert_eq!(seen.len(), 100);
        let q = FilePlan::new(mk(100), 2, 42);
        assert_eq!(p.files_for_call(7), q.files_for_call(7));
        let r = FilePlan::new(mk(100), 2, 43);
        assert_ne!(p.files_for_call(7), r.files_for_call(7));
    }
    #[test]
    fn repeat_reshuffles_after_full_pass() {
        let p = FilePlan::new(mk(10), 1, 1);
        let first: Vec<_> = (0..10).map(|i| p.files_for_call(i)[0].path.clone()).collect();
        let second: Vec<_> = (10..20).map(|i| p.files_for_call(i)[0].path.clone()).collect();
        assert_ne!(first, second);
        let mut s = second.clone();
        s.sort();
        let mut f = first.clone();
        f.sort();
        assert_eq!(s, f);
    }
    #[test]
    fn shortage_math() {
        let s = shortage(95, 100, 1).unwrap();
        assert_eq!((s.needed, s.max_calls), (100, 95));
        assert_eq!(shortage(100, 50, 2), None);
        assert_eq!(shortage(99, 50, 2).unwrap().max_calls, 49);
    }
}
