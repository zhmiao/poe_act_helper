//! Zone layouts and the deep decoder.
//!
//! Layout images come from exile-UI's `layouts_2` branch and are named
//! `<areaID> <variant>.jpg`:
//! - `g1_4 1.jpg`, `g1_4 2.jpg` - the possible layouts of a zone
//! - `g1_13_1 2_1.jpg` - a deeper choice once you know it's layout 2 (the "deep decoder")
//! - `g1_8 x.jpg`, `g1_8 x_x.jpg` - extra info shown at that depth, not a choice

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const REMOTE_BASE: &str = "https://raw.githubusercontent.com/Lailloken/Exile-UI/refs/heads/layouts_2/";

/// Zones where exile-UI turns off rotate/flip (whole zone, or one image).
const ROTATE_BLOCK: &[&str] = &[
    "g1_2", "g1_4", "g1_7", "g1_8 1", "g1_11", "g1_12", "g1_14", "g1_15", "g2_2", "g2_4_3 1", "g2_4_3 2",
    "g2_4_3 3", "g2_4_3 4", "g2_6", "g3_11", "g3_16",
];

pub fn can_transform(zone: &str, variant: &str) -> bool {
    !ROTATE_BLOCK.contains(&zone) && !ROTATE_BLOCK.contains(&format!("{zone} {variant}").as_str())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    Rotate(i32),
    FlipH,
    FlipV,
}

/// All layout images found on disk, by zone.
#[derive(Default)]
pub struct LayoutIndex {
    /// zone -> variant -> file
    pub zones: HashMap<String, BTreeMap<String, PathBuf>>,
    pub explanation: Option<PathBuf>,
}

impl LayoutIndex {
    pub fn scan(dir: &Path) -> Self {
        let mut idx = LayoutIndex::default();
        let Ok(rd) = std::fs::read_dir(dir) else { return idx };
        for e in rd.flatten() {
            let path = e.path();
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(str::to_lowercase) else { continue };
            if !matches!(path.extension().and_then(|s| s.to_str()), Some("jpg" | "png")) {
                continue;
            }
            if stem == "explanation" {
                idx.explanation = Some(path);
                continue;
            }
            if let Some((zone, variant)) = stem.split_once(' ') {
                idx.zones.entry(zone.to_string()).or_default().insert(variant.to_string(), path);
            }
        }
        idx
    }

    pub fn count(&self) -> usize {
        self.zones.values().map(|v| v.len()).sum()
    }

    /// Resolves a log area ID to the zone key used by the image files.
    pub fn zone_key(&self, area: &str) -> Option<String> {
        if self.zones.contains_key(area) {
            return Some(area.to_string());
        }
        let bare = area.strip_prefix("c_")?;
        self.zones.contains_key(bare).then(|| bare.to_string())
    }

    pub fn has_children(&self, zone: &str, variant: &str) -> bool {
        self.zones
            .get(zone)
            .is_some_and(|z| z.keys().any(|k| k.starts_with(&format!("{variant}_")) && !k.starts_with('x')))
    }
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub variant: String,
    pub path: PathBuf,
    /// Extra info image ("x"), not something to pick.
    pub info: bool,
    pub has_children: bool,
    /// 1-based number shown on screen and used by the number keys.
    pub number: Option<usize>,
}

/// Your picks for one zone instance.
#[derive(Debug, Clone, Default)]
pub struct ZoneState {
    /// Chosen layout so far, e.g. "2_1" (empty = top level).
    pub subzone: String,
    pub excluded: HashSet<String>,
    pub ops: HashMap<String, Vec<Op>>,
}

impl ZoneState {
    pub fn depth(&self) -> usize {
        if self.subzone.is_empty() {
            0
        } else {
            self.subzone.split('_').count()
        }
    }

    pub fn is_default(&self) -> bool {
        self.subzone.is_empty() && self.excluded.is_empty() && self.ops.values().all(|v| v.is_empty())
    }
}

/// What to show for a zone at its current depth.
pub fn candidates(idx: &LayoutIndex, zone: &str, st: &mut ZoneState) -> Vec<Candidate> {
    let Some(files) = idx.zones.get(zone) else { return Vec::new() };
    let depth = st.depth();
    let info_name = vec!["x"; depth + 1].join("_");
    let prefix = if st.subzone.is_empty() { String::new() } else { format!("{}_", st.subzone) };

    let collect = |st: &ZoneState| -> Vec<Candidate> {
        let mut out = Vec::new();
        let mut n = 0;
        for (v, path) in files {
            let info = *v == info_name;
            let choice = !v.starts_with('x')
                && v.starts_with(&prefix)
                && v.split('_').count() == depth + 1;
            if !(info || choice) || st.excluded.contains(v) {
                continue;
            }
            let number = (!info).then(|| {
                n += 1;
                n
            });
            out.push(Candidate {
                variant: v.clone(),
                path: path.clone(),
                info,
                has_children: !info && idx.has_children(zone, v),
                number,
            });
        }
        // Info images last, like exile-UI.
        out.sort_by_key(|c| c.info);
        out
    };

    let out = collect(st);
    if !out.iter().any(|c| !c.info) && !st.excluded.is_empty() {
        // You ruled everything out: start this level over.
        st.excluded.clear();
        return collect(st);
    }
    out
}

/// Left click / number key: "it's this one".
pub fn pick(idx: &LayoutIndex, zone: &str, st: &mut ZoneState, variant: &str) {
    let cands = candidates(idx, zone, st);
    if idx.has_children(zone, variant) {
        // Go one level deeper; the children start with this image's rotation.
        let ops = st.ops.get(variant).cloned().unwrap_or_default();
        st.subzone = variant.to_string();
        st.excluded.clear();
        if let Some(files) = idx.zones.get(zone) {
            for k in files.keys().filter(|k| k.starts_with(&format!("{variant}_"))) {
                st.ops.insert(k.clone(), ops.clone());
            }
        }
    } else {
        for c in cands.iter().filter(|c| !c.info && c.variant != variant) {
            st.excluded.insert(c.variant.clone());
        }
    }
}

/// Right click: "it's not this one".
pub fn reject(st: &mut ZoneState, variant: &str) {
    st.excluded.insert(variant.to_string());
}

/// Back up one level of the deep decoder.
pub fn back(st: &mut ZoneState) {
    st.excluded.clear();
    st.subzone = match st.subzone.rfind('_') {
        Some(p) => st.subzone[..p].to_string(),
        None => String::new(),
    };
}

pub fn add_op(st: &mut ZoneState, variant: &str, op: Op) {
    let list = st.ops.entry(variant.to_string()).or_default();
    match (list.last_mut(), op) {
        (Some(Op::Rotate(a)), Op::Rotate(b)) => {
            *a = (*a + b).rem_euclid(360);
            if *a == 0 {
                list.pop();
            }
        }
        (Some(last), o) if *last == o && o != Op::Rotate(0) => {
            list.pop();
        }
        _ => list.push(op),
    }
}

pub fn apply_ops(mut img: image::DynamicImage, ops: &[Op]) -> image::DynamicImage {
    for op in ops {
        img = match op {
            Op::Rotate(a) => match a.rem_euclid(360) {
                90 => img.rotate90(),
                180 => img.rotate180(),
                270 => img.rotate270(),
                _ => img,
            },
            Op::FlipH => img.fliph(),
            Op::FlipV => img.flipv(),
        };
    }
    img
}

// ---------- downloading ----------

#[derive(Debug, Clone, Default)]
pub struct DownloadStatus {
    pub running: bool,
    pub done: usize,
    pub total: usize,
    pub message: String,
    pub finished: bool,
}

fn encode(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn get_text(url: &str) -> Result<String, String> {
    ureq::get(url)
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())
}

/// Version number of the layouts online.
pub fn remote_version() -> Result<u32, String> {
    let v: serde_json::Value = serde_json::from_str(&get_text(&format!("{REMOTE_BASE}{}", encode("version 2.json")))?)
        .map_err(|e| e.to_string())?;
    v["version"].as_u64().map(|v| v as u32).ok_or_else(|| "no version".into())
}

pub fn local_version(dir: &Path) -> Option<u32> {
    let s = std::fs::read_to_string(dir.join("version.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&s).ok()?;
    v["version"].as_u64().map(|v| v as u32)
}

/// Downloads any missing layout images and removes ones no longer listed.
pub fn download(dir: PathBuf, status: Arc<Mutex<DownloadStatus>>) {
    let set = |f: &dyn Fn(&mut DownloadStatus)| f(&mut status.lock().unwrap());
    let result = (|| -> Result<usize, String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let version = remote_version()?;
        let list: HashMap<String, serde_json::Value> =
            serde_json::from_str(&get_text(&format!("{REMOTE_BASE}{}", encode("file-list 2.json")))?)
                .map_err(|e| e.to_string())?;
        let names: Vec<&String> = list.keys().filter(|n| !n.contains(['/', '\\']) && !n.starts_with('.')).collect();
        set(&|s| s.total = names.len());
        // Fetch missing files on a few threads at once.
        let missing: Vec<&String> = names.iter().copied().filter(|n| !dir.join(n).exists()).collect();
        let present = names.len() - missing.len();
        set(&|s| s.done = present);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(name) = missing.get(i) else { break };
                    let url = format!("{REMOTE_BASE}{}/{}", encode("zones 2"), encode(name));
                    let res = ureq::get(&url)
                        .call()
                        .map_err(|e| e.to_string())
                        .and_then(|mut r| r.body_mut().read_to_vec().map_err(|e| e.to_string()))
                        .and_then(|b| std::fs::write(dir.join(name), b).map_err(|e| e.to_string()));
                    match res {
                        Ok(()) => status.lock().unwrap().done += 1,
                        Err(e) => errors.lock().unwrap().push(format!("{name}: {e}")),
                    }
                });
            }
        });
        let errors = errors.into_inner().unwrap();
        if let Some(e) = errors.first() {
            return Err(format!("{} files failed, e.g. {e}", errors.len()));
        }
        let fetched = missing.len();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if (n.ends_with(".jpg") || n.ends_with(".png")) && !list.contains_key(&n) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        std::fs::write(dir.join("version.json"), format!("{{\"version\": {version}}}")).map_err(|e| e.to_string())?;
        Ok(fetched)
    })();
    set(&|s| {
        s.running = false;
        s.finished = true;
        s.message = match &result {
            Ok(n) => format!("Layouts up to date ({n} new files)."),
            Err(e) => format!("Download failed: {e}"),
        };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_index() -> LayoutIndex {
        let mut idx = LayoutIndex::default();
        let mut z = BTreeMap::new();
        for v in ["1", "2", "x", "2_1", "2_2", "x_x", "2_1_1", "2_1_2"] {
            z.insert(v.to_string(), PathBuf::from(format!("z {v}.jpg")));
        }
        idx.zones.insert("z".into(), z);
        idx
    }

    fn names(c: &[Candidate]) -> Vec<&str> {
        c.iter().map(|c| c.variant.as_str()).collect()
    }

    #[test]
    fn deep_decoder_walk() {
        let idx = fake_index();
        let mut st = ZoneState::default();
        assert_eq!(names(&candidates(&idx, "z", &mut st)), ["1", "2", "x"]);
        pick(&idx, "z", &mut st, "2");
        assert_eq!(st.subzone, "2");
        assert_eq!(names(&candidates(&idx, "z", &mut st)), ["2_1", "2_2", "x_x"]);
        pick(&idx, "z", &mut st, "2_1");
        assert_eq!(names(&candidates(&idx, "z", &mut st)), ["2_1_1", "2_1_2"]);
        pick(&idx, "z", &mut st, "2_1_2");
        assert_eq!(names(&candidates(&idx, "z", &mut st)), ["2_1_2"]);
        back(&mut st);
        assert_eq!(st.subzone, "2");
    }

    #[test]
    fn reject_all_resets() {
        let idx = fake_index();
        let mut st = ZoneState::default();
        reject(&mut st, "1");
        assert_eq!(names(&candidates(&idx, "z", &mut st)), ["2", "x"]);
        reject(&mut st, "2");
        assert_eq!(names(&candidates(&idx, "z", &mut st)), ["1", "2", "x"]);
    }

    #[test]
    fn rotations_merge() {
        let mut st = ZoneState::default();
        add_op(&mut st, "1", Op::Rotate(90));
        add_op(&mut st, "1", Op::Rotate(270));
        assert!(st.ops["1"].is_empty());
        add_op(&mut st, "1", Op::FlipH);
        add_op(&mut st, "1", Op::FlipH);
        assert!(st.ops["1"].is_empty());
    }
}

#[cfg(test)]
mod net_tests {
    use super::*;

    /// Real download from GitHub; run with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn downloads_real_layouts() {
        let dir = std::env::temp_dir().join("poe2-layouts-test");
        let st = Arc::new(Mutex::new(DownloadStatus::default()));
        download(dir.clone(), st.clone());
        let s = st.lock().unwrap().clone();
        assert!(s.message.starts_with("Layouts up to date"), "{}", s.message);
        let idx = LayoutIndex::scan(&dir);
        assert!(idx.count() > 300, "{}", idx.count());
        assert!(idx.explanation.is_some());
        let mut zs = ZoneState::default();
        let c = candidates(&idx, "g1_13_1", &mut zs);
        let names: Vec<_> = c.iter().map(|c| c.variant.as_str()).collect();
        assert_eq!(names, ["1", "2", "x"]);
        pick(&idx, "g1_13_1", &mut zs, "2");
        let names: Vec<_> = candidates(&idx, "g1_13_1", &mut zs).iter().map(|c| c.variant.clone()).collect();
        assert_eq!(names, ["2_1", "2_2", "2_3"]);
        assert_eq!(local_version(&dir), Some(1));
    }
}
