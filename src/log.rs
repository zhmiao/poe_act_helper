//! Reads the game's Client.txt log, the same way exile-UI does:
//! every zone change writes a line like
//! `... Generating level 12 area "G1_13_1" with seed 123456789`.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct AreaInfo {
    pub id: String,
    pub level: u32,
    pub seed: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LogEvent {
    Area(AreaInfo),
    CharLevel { name: String, class: String, level: u32 },
}

/// Parses one line of Client.txt.
pub fn parse_line(line: &str) -> Option<LogEvent> {
    if let Some(pos) = line.find("Generating level ") {
        let rest = &line[pos + "Generating level ".len()..];
        let level: u32 = rest.split_whitespace().next()?.parse().ok()?;
        let q1 = rest.find("area \"")? + 6;
        let q2 = rest[q1..].find('"')? + q1;
        let mut id = rest[q1..q2].to_lowercase();
        // exile-UI: some PoE2 area IDs are written with a stray trailing underscore.
        if id == "c_g2_9_2_" || id == "c_g3_16_" {
            id.pop();
        }
        let seed = rest
            .find("with seed ")
            .and_then(|p| rest[p + 10..].trim().split_whitespace().next()?.parse().ok())
            .unwrap_or(0);
        return Some(LogEvent::Area(AreaInfo { id, level, seed }));
    }
    // "... [INFO Client 1234] : Name (Class) is now level 12"
    if let Some(pos) = line.find(" is now level ") {
        let level: u32 = line[pos + 14..].trim().parse().ok()?;
        let head = &line[..pos];
        let head = head.rsplit("] ").next()?.trim_start_matches(": ").trim();
        let open = head.rfind(" (")?;
        let name = head[..open].trim().to_string();
        let class = head[open + 2..].trim_end_matches(')').to_string();
        if name.is_empty() || name.contains(' ') {
            return None;
        }
        return Some(LogEvent::CharLevel { name, class, level });
    }
    None
}

/// Follows Client.txt as the game writes to it.
pub struct LogTail {
    pub path: PathBuf,
    pos: u64,
    partial: String,
}

/// How much of the end of the log to read on startup to find the current zone.
const STARTUP_SCAN: u64 = 2 * 1024 * 1024;

impl LogTail {
    /// Opens the log and returns the events found near its end, so the app
    /// knows the zone you are in right now.
    pub fn open(path: &Path) -> std::io::Result<(Self, Vec<LogEvent>)> {
        let mut f = File::open(path)?;
        let len = f.metadata()?.len();
        let start = len.saturating_sub(STARTUP_SCAN);
        f.seek(SeekFrom::Start(start))?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        let text = String::from_utf8_lossy(&buf);
        let events = text.lines().filter_map(parse_line).collect();
        Ok((
            LogTail { path: path.to_path_buf(), pos: start + buf.len() as u64, partial: String::new() },
            events,
        ))
    }

    /// Reads whatever was appended since the last call.
    pub fn poll(&mut self) -> std::io::Result<Vec<LogEvent>> {
        let mut f = File::open(&self.path)?;
        let len = f.metadata()?.len();
        if len < self.pos {
            // The log was cleared or replaced.
            self.pos = 0;
            self.partial.clear();
        }
        if len == self.pos {
            return Ok(Vec::new());
        }
        f.seek(SeekFrom::Start(self.pos))?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        self.pos += buf.len() as u64;
        self.partial.push_str(&String::from_utf8_lossy(&buf));
        let mut events = Vec::new();
        while let Some(nl) = self.partial.find('\n') {
            let line: String = self.partial.drain(..=nl).collect();
            if let Some(e) = parse_line(line.trim_end()) {
                events.push(e);
            }
        }
        Ok(events)
    }
}

/// Usual places PoE2 keeps its log on Windows.
pub fn default_log_paths() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for drive in ["C:", "D:", "E:"] {
        for base in [
            r"\Program Files (x86)\Grinding Gear Games\Path of Exile 2",
            r"\Program Files\Grinding Gear Games\Path of Exile 2",
            r"\Program Files (x86)\Steam\steamapps\common\Path of Exile 2",
            r"\Program Files\Steam\steamapps\common\Path of Exile 2",
            r"\SteamLibrary\steamapps\common\Path of Exile 2",
            r"\Games\Path of Exile 2",
        ] {
            v.push(PathBuf::from(format!(r"{drive}{base}\logs\Client.txt")));
        }
    }
    v
}

pub fn detect_log_path() -> Option<PathBuf> {
    default_log_paths().into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_area_line() {
        let l = r#"2024/12/06 20:30:12 123456 cff94598 [DEBUG Client 1234] Generating level 12 area "G1_13_1" with seed 2891372489"#;
        assert_eq!(
            parse_line(l),
            Some(LogEvent::Area(AreaInfo { id: "g1_13_1".into(), level: 12, seed: 2891372489 }))
        );
    }

    #[test]
    fn fixes_bugged_ids() {
        let l = r#"x [DEBUG Client 1] Generating level 30 area "c_g3_16_" with seed 1"#;
        match parse_line(l) {
            Some(LogEvent::Area(a)) => assert_eq!(a.id, "c_g3_16"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_level_up() {
        let l = "2024/12/06 20:31:00 1 2 [INFO Client 1234] : Testchar (Witch) is now level 7";
        assert_eq!(
            parse_line(l),
            Some(LogEvent::CharLevel { name: "Testchar".into(), class: "Witch".into(), level: 7 })
        );
    }

    #[test]
    fn ignores_chat() {
        assert_eq!(parse_line("x [INFO Client 1] @From Someone: hi"), None);
    }
}
