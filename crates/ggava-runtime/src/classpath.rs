//! Classpath: directory and JAR sources of classfiles.

use crate::error::VmError;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// One classpath entry, opened once, consulted lazily.
pub enum CpEntry {
    /// A directory tree (possibly a class output root).
    Dir(PathBuf),
    /// A JAR: pre-indexed name -> (offset ranges). The whole archive is
    /// read once; uncompressed entries are decompressed on demand.
    Jar(zip::ZipArchive<std::io::BufReader<fs::File>>, HashMap<String, usize>),
}

pub struct Classpath {
    entries: Vec<CpEntry>,
}

impl Classpath {
    /// Builds from a `-cp`-style string (`:`-separated on Unix).
    pub fn from_string(spec: &str) -> Result<Classpath, VmError> {
        let mut entries = Vec::new();
        for part in spec.split(':') {
            if part.is_empty() {
                continue;
            }
            entries.push(open_entry(part)?);
        }
        Ok(Classpath { entries })
    }

    pub fn empty() -> Classpath {
        Classpath { entries: Vec::new() }
    }

    pub fn entries(&self) -> &[CpEntry] {
        &self.entries
    }

    /// Fetches classfile bytes for internal name `name` (e.g. `pkg/Foo`).
    /// Reads an arbitrary resource by exact name (no .class extension
    /// rewrite): classpath dirs first, then jars.
    pub fn read_resource(&mut self, name: &str) -> Option<Vec<u8>> {
        for e in &mut self.entries {
            match e {
                CpEntry::Dir(root) => {
                    let mut p = root.clone();
                    for seg in name.split('/') {
                        if seg.contains('\\') || seg == ".." {
                            return None; // refuse path escapes
                        }
                        p.push(seg);
                    }
                    if let Ok(bytes) = fs::read(&p) {
                        return Some(bytes);
                    }
                }
                CpEntry::Jar(archive, index) => {
                    if let Some(i) = index.get(name).copied() {
                        use std::io::Read;
                        let mut f = archive.by_index(i).ok()?;
                        let mut buf = Vec::with_capacity(f.size() as usize);
                        f.read_to_end(&mut buf).ok()?;
                        return Some(buf);
                    }
                }
            }
        }
        None
    }

    /// Absolute filesystem path of a resource (file OR directory) on a Dir
    /// classpath root, canonicalized. Returns None for jar-only hits.
    pub fn resource_abs_path(&mut self, name: &str) -> Option<std::path::PathBuf> {
        for e in &mut self.entries {
            if let CpEntry::Dir(root) = e {
                let mut p = root.clone();
                let mut ok = true;
                for seg in name.split('/') {
                    if seg.contains('\\') || seg == ".." {
                        ok = false;
                        break;
                    }
                    p.push(seg);
                }
                if ok && p.exists() {
                    return p.canonicalize().ok();
                }
            }
        }
        None
    }

    /// True when `name` exists as a DIRECTORY entry (a package root) on the
    /// classpath. Directory resources resolve to URLs (MC's pack builder
    /// checks getResource("data") before walking); read_resource only
    /// covers files.
    pub fn has_resource_dir(&mut self, name: &str) -> bool {
        for e in &mut self.entries {
            if let CpEntry::Dir(root) = e {
                let mut p = root.clone();
                for seg in name.split('/') {
                    if seg.contains('\\') || seg == ".." {
                        return false; // refuse path escapes
                    }
                    p.push(seg);
                }
                if p.is_dir() {
                    return true;
                }
            }
        }
        false
    }

    pub fn load(&mut self, name: &str) -> Option<Vec<u8>> {
        for e in &mut self.entries {
            match e {
                CpEntry::Dir(root) => {
                    let mut p = root.clone();
                    for seg in name.split('/') {
                        if seg.contains('\\') || seg == ".." {
                            return None; // refuse path escapes
                        }
                        p.push(seg);
                    }
                    p.set_extension("class");
                    if let Ok(bytes) = fs::read(&p) {
                        return Some(bytes);
                    }
                }
                CpEntry::Jar(archive, index) => {
                    if let Some(i) = index.get(name).copied() {
                        use std::io::Read;
                        let mut f = archive.by_index(i).ok()?;
                        let mut buf = Vec::with_capacity(f.size() as usize);
                        f.read_to_end(&mut buf).ok()?;
                        return Some(buf);
                    }
                }
            }
        }
        None
    }
}

fn open_entry(path: &str) -> Result<CpEntry, VmError> {
    let p = Path::new(path);
    if p.is_dir() {
        return Ok(CpEntry::Dir(p.to_path_buf()));
    }
    if p.is_file() && (path.ends_with(".jar") || path.ends_with(".zip")) {
        let file = fs::File::open(p).map_err(|e| VmError::Classpath(format!("{path}: {e}")))?;
        let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file))
            .map_err(|e| VmError::Classpath(format!("{path}: {e}")))?;
        let mut index = HashMap::new();
        for i in 0..archive.len() {
            if let Ok(n) = archive.by_index(i) {
                let name = n.name().to_string();
                if name.ends_with(".class") {
                    let internal = name.trim_end_matches(".class").to_string();
                    index.entry(internal).or_insert(i);
                } else if name == "META-INF/MANIFEST.MF" {
                    index.insert("__MANIFEST__".to_string(), i);
                }
            }
        }
        return Ok(CpEntry::Jar(archive, index));
    }
    // Nonexistent path: silently ignore, like `java` does.
    Ok(CpEntry::Dir(p.to_path_buf()))
}

/// Reads `Main-Class` from a jar's manifest, if present.
pub fn jar_main_class(path: &str) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).ok()?;
    let mut i = None;
    for k in 0..archive.len() {
        if let Ok(n) = archive.by_index_raw(k) {
            if n.name() == "META-INF/MANIFEST.MF" {
                i = Some(k);
                break;
            }
        }
    }
    let i = i?;
    use std::io::Read;
    let mut f = archive.by_index(i).ok()?;
    let mut buf = String::new();
    f.read_to_string(&mut buf).ok()?;
    for line in buf.lines() {
        if let Some(rest) = line.strip_prefix("Main-Class:") {
            return Some(rest.trim().replace('.', "/"));
        }
        // Manifest continuation lines (two-space prefix) only follow a
        // header we care about; ignore them for Main-Class simplicity.
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_classpath() {
        let mut cp = Classpath::empty();
        assert!(cp.load("Foo").is_none());
    }

    #[test]
    fn from_string_parses_parts() {
        let cp = Classpath::from_string("/nonexistent:/also/nonexistent").unwrap();
        assert_eq!(cp.entries().len(), 2);
    }
}
