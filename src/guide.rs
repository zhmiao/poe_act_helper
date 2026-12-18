//! Leveling guide: loads exile-UI's PoE2 default guide, works out which
//! step you are on, and turns its markup into colored pieces for the UI.
//!
//! Guide markup (from exile-UI):
//! - `(img:name)` icon, `(color:rrggbb)word` colored word, `(quest:a_b)` quest item
//! - `areaidg1_4` a zone (shown by name), `;; comment` is ignored
//! - `(hint)_` a smaller sub-line, `optional:` / `leaguestart:` / `twinkrun:` filters
//! - `<word>` highlighted item, `kill boss` boss highlighted, `_` means space

use crate::areas::Areas;
use eframe::egui::Color32;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Step {
    /// e.g. ("league-start", "yes")
    pub condition: Option<(String, String)>,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct GuideOpts {
    pub optionals: bool,
    pub leaguestart: bool,
}

pub struct Guide {
    pub steps: Vec<Step>,
    /// Hint image names (spaces, not underscores), e.g. "glow-roots".
    pub hint_keys: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Text(String, Color32),
    Icon(String),
}

#[derive(Debug, Clone)]
pub struct Line {
    pub hint: bool,
    pub optional: bool,
    pub pieces: Vec<Piece>,
}

const ORANGE: Color32 = Color32::from_rgb(0xFF, 0x81, 0x11);
const AREA: Color32 = Color32::from_rgb(0xFE, 0xC0, 0x76);
const YELLOW: Color32 = Color32::from_rgb(0xFF, 0xDB, 0x1F);
const PURPLE: Color32 = Color32::from_rgb(0xCC, 0x99, 0xFF);
const AQUA: Color32 = Color32::from_rgb(0x00, 0xFF, 0xFF);

fn named_color(s: &str) -> Option<Color32> {
    Some(match s.to_lowercase().as_str() {
        "aqua" => AQUA,
        "lime" => Color32::from_rgb(0, 0xFF, 0),
        "yellow" => Color32::YELLOW,
        "red" => Color32::RED,
        "white" => Color32::WHITE,
        "fuchsia" => Color32::from_rgb(0xFF, 0, 0xFF),
        hex if hex.len() == 6 => {
            let v = u32::from_str_radix(hex, 16).ok()?;
            Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }
        _ => return None,
    })
}

impl Guide {
    pub fn load(hint_keys: Vec<String>) -> Self {
        let v: Value = serde_json::from_str(include_str!("../assets/guide.json")).expect("bundled guide.json");
        let mut steps = Vec::new();
        for act in v.as_array().into_iter().flatten() {
            for step in act.as_array().into_iter().flatten() {
                let (condition, lines) = match step {
                    Value::Array(lines) => (None, lines.clone()),
                    Value::Object(o) => {
                        let cond = o.get("condition").and_then(|c| {
                            let c = c.as_array()?;
                            Some((c.first()?.as_str()?.to_string(), c.get(1)?.as_str()?.to_string()))
                        });
                        (cond, o.get("lines").and_then(|l| l.as_array()).cloned().unwrap_or_default())
                    }
                    _ => continue,
                };
                let lines = lines.iter().filter_map(|l| l.as_str().map(str::to_string)).collect();
                steps.push(Step { condition, lines });
            }
        }
        Guide { steps, hint_keys }
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn step_visible(&self, i: usize, o: GuideOpts) -> bool {
        match self.steps.get(i).and_then(|s| s.condition.as_ref()) {
            Some((k, v)) if k == "league-start" => (v == "yes") == o.leaguestart,
            _ => i < self.steps.len(),
        }
    }

    /// First visible step at or after `i` (clamped to the last step).
    pub fn normalize(&self, mut i: usize, o: GuideOpts) -> usize {
        while i + 1 < self.len() && !self.step_visible(i, o) {
            i += 1;
        }
        i.min(self.len().saturating_sub(1))
    }

    pub fn next(&self, i: usize, o: GuideOpts) -> usize {
        if i + 1 >= self.len() {
            return i;
        }
        self.normalize(i + 1, o)
    }

    pub fn prev(&self, i: usize, o: GuideOpts) -> usize {
        let mut j = i;
        while j > 0 {
            j -= 1;
            if self.step_visible(j, o) {
                return j;
            }
        }
        i
    }

    /// The raw lines of a step that pass the optional/league filters.
    fn kept_lines(&self, i: usize, o: GuideOpts) -> Vec<&str> {
        let Some(step) = self.steps.get(i) else { return Vec::new() };
        let mut out = Vec::new();
        let mut parent_hidden = false;
        for line in &step.lines {
            let line = line.as_str();
            let is_hint = line.contains("(hint)_");
            let hidden = (!o.optionals && line.contains("optional:"))
                || (!o.leaguestart && line.contains("leaguestart:"))
                || (o.leaguestart && line.contains("twinkrun:"));
            // Hints follow the line above them.
            if is_hint && parent_hidden || hidden {
                if !is_hint {
                    parent_hidden = true;
                }
                continue;
            }
            if !is_hint {
                parent_hidden = false;
            }
            if line.contains("quest-check") {
                continue;
            }
            out.push(line);
        }
        out
    }

    /// The zone this step ends in; entering it advances the guide.
    pub fn target_area(&self, i: usize, o: GuideOpts) -> Option<String> {
        let mut target = None;
        for line in self.kept_lines(i, o) {
            if line.contains("(hint)_") {
                continue;
            }
            let line = strip_comment(line);
            for word in line.split(' ') {
                if let Some(p) = word.find("areaid") {
                    target = Some(word[p + 6..].trim_end_matches([',', ')', '.']).to_lowercase());
                }
            }
        }
        target
    }

    /// Next step (after `from`) whose target is `area`, for "jump to my zone".
    pub fn find_step_for_area(&self, from: usize, area: &str, o: GuideOpts) -> Option<usize> {
        (from..self.len()).find(|&i| self.step_visible(i, o) && self.target_area(i, o).as_deref() == Some(area))
    }

    /// Where the guide should be after you enter `area`, or None to stay put.
    ///
    /// - Entering the current step's target zone moves to the next step.
    /// - Entering a zone that a later step leads to, and that no step up to
    ///   now has led to, means you're ahead of the guide (or started the app
    ///   mid-campaign), so it jumps to the step after that one.
    /// - Towns, hideouts and zones the guide already took you to are revisits
    ///   (selling, side trips) and don't move it.
    pub fn sync(&self, step: usize, area: &str, o: GuideOpts) -> Option<usize> {
        let area = area.strip_prefix("c_").unwrap_or(area);
        if self.target_area(step, o).as_deref() == Some(area) {
            return Some(self.next(step, o));
        }
        if area.ends_with("_town") || area.contains("hideout") {
            return None;
        }
        let visited = (0..step).any(|i| self.step_visible(i, o) && self.target_area(i, o).as_deref() == Some(area));
        if visited {
            return None;
        }
        let j = self.find_step_for_area(step + 1, area, o)?;
        Some(self.next(j, o))
    }

    /// Hint image keys mentioned in a step.
    pub fn hints_in_step(&self, i: usize, o: GuideOpts) -> Vec<String> {
        let mut out = Vec::new();
        for line in self.kept_lines(i, o) {
            let l = line.replace('_', " ");
            for k in &self.hint_keys {
                if l.contains(k.as_str()) && !out.contains(k) {
                    out.push(k.clone());
                }
            }
        }
        out
    }

    /// Turns a step into display lines.
    pub fn render(&self, i: usize, o: GuideOpts, areas: &Areas, current_act: &str) -> Vec<Line> {
        self.kept_lines(i, o)
            .into_iter()
            .map(|l| self.render_line(l, areas, current_act))
            .collect()
    }

    fn render_line(&self, raw: &str, areas: &Areas, current_act: &str) -> Line {
        let hint = raw.contains("(hint)_");
        let optional = raw.contains("optional:");
        let mut step = raw.to_string();
        for tag in ["optional: ", "leaguestart: ", "twinkrun: ", "optional:", "leaguestart:", "twinkrun:"] {
            step = step.replace(tag, "");
        }
        step = strip_comment(&step).to_string();
        step = step.replace(": ", " : ").replace(". ", " . ").replace(", ", " , ");
        for k in &self.hint_keys {
            if k.contains(' ') && step.contains(k.as_str()) {
                step = step.replace(k.as_str(), &k.replace(' ', "_"));
            }
        }

        let mut parts: Vec<String> = Vec::new();
        for (n, w) in step.split(' ').enumerate() {
            if w.is_empty() || (n == 0 && w == ",") {
                continue;
            }
            if !w.starts_with('(') && w.ends_with(')') && w.len() > 1 && !w.contains('(') {
                parts.push(w[..w.len() - 1].to_string());
                parts.push(")".into());
            } else {
                parts.push(w.to_string());
            }
        }

        let mut pieces = Vec::new();
        let mut kill = false;
        for (idx, part) in parts.iter().enumerate() {
            if part.contains("(lvl:") {
                continue;
            }
            if let Some(p) = part.find("(img:") {
                let name = &part[p + 5..];
                let name = name[..name.find(')').unwrap_or(name.len())].replace(' ', "_");
                pieces.push(Piece::Icon(name));
                continue;
            }
            let mut text = part.replace(['<', '>'], "").replace("arena:", "").replace("(hint)", "");
            let mut color = Color32::WHITE;
            let prev_img = idx > 0 && (parts[idx - 1].contains("img:arena") || parts[idx - 1].contains("img:in-out2"));
            if prev_img && part != "," {
                color = PURPLE;
            } else if part.contains("areaid") {
                color = AREA;
            } else if (kill && !matches!(part.as_str(), "everything" | "it")) || part.contains("arena:") {
                color = ORANGE;
            } else if part.contains('<') && part.contains('>') {
                color = YELLOW;
            } else if part.contains("(quest:") {
                color = Color32::from_rgb(0, 0xFF, 0);
            }
            if let Some(p) = text.find("areaid") {
                let id = text[p + 6..].to_lowercase();
                let a = crate::areas::act_of(&id);
                let name = areas.name(&id);
                text = if !a.is_empty() && a != current_act { format!("{a} | {name}") } else { name };
            }
            text = text.replace('_', " ");
            if let Some(p) = text.find("(quest:") {
                let end = text[p..].find(')').map(|e| p + e).unwrap_or(text.len());
                let inner = text[p + 7..end].to_string();
                text.replace_range(p..(end + 1).min(text.len()), &inner);
            }
            if let Some(p) = text.find("(color:") {
                let end = text[p..].find(')').map(|e| p + e).unwrap_or(text.len());
                if let Some(c) = named_color(&text[p + 7..end]) {
                    color = c;
                }
                text.replace_range(p..(end + 1).min(text.len()), "");
            }
            if self.hint_keys.iter().any(|k| part.replace('_', " ").contains(k.as_str())) {
                color = AQUA;
            }
            let text = text.trim().to_string();
            kill = part == "kill";
            if text.is_empty() {
                continue;
            }
            pieces.push(Piece::Text(text, color));
        }
        Line { hint, optional, pieces }
    }
}

fn strip_comment(s: &str) -> &str {
    match s.find(" ;") {
        Some(p) => &s[..p],
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide() -> Guide {
        Guide::load(vec!["glow-roots".into(), "rough world-map guidance".into()])
    }
    const LS: GuideOpts = GuideOpts { optionals: true, leaguestart: true };

    #[test]
    fn first_step_targets_town() {
        let g = guide();
        assert!(g.len() > 100);
        assert_eq!(g.target_area(0, LS).as_deref(), Some("g1_town"));
    }

    #[test]
    fn hint_lines_do_not_set_target() {
        let g = guide();
        // Step 4: "(hint)_ ... areaidg1_6" then "follow river ...: areaidg1_5"
        assert_eq!(g.target_area(3, LS).as_deref(), Some("g1_5"));
    }

    #[test]
    fn renders_area_names() {
        let g = guide();
        let a = Areas::load();
        let lines = g.render(0, LS, &a, "a1");
        let last = lines.last().unwrap();
        assert!(last.pieces.contains(&Piece::Text("Clearfell Encamp.".into(), AREA)), "{:?}", last.pieces);
    }

    #[test]
    fn finds_hints() {
        let g = guide();
        assert_eq!(g.hints_in_step(3, LS), vec!["glow-roots".to_string()]);
    }

    #[test]
    fn sync_catches_up_mid_campaign() {
        let g = guide();
        let doryani = 73; // step 74: "doryani cut-scene ... enter kingsmarch"
        assert_eq!(g.target_area(doryani, LS).as_deref(), Some("g4_town"));
        // In Ngakanu (hostile) while the guide still shows the Doryani step.
        let j = g.sync(doryani, "g4_11_1b", LS).unwrap();
        assert_eq!(g.target_area(g.prev(j, LS), LS).as_deref(), Some("g4_11_1b"));
        // Normal step-by-step advance still works.
        assert_eq!(g.sync(doryani, "g4_town", LS), Some(g.next(doryani, LS)));
    }

    #[test]
    fn sync_walks_whole_guide_in_order() {
        let g = guide();
        for o in [LS, GuideOpts { optionals: false, leaguestart: false }] {
            let mut step = g.normalize(0, o);
            let mut guard = 0;
            while let Some(t) = g.target_area(step, o) {
                let n = g.sync(step, &t, o).unwrap();
                if n == step {
                    break; // end of guide
                }
                assert!(n > step);
                step = n;
                guard += 1;
                assert!(guard < 1000);
            }
            assert!(step + 3 > g.len(), "stopped at step {step} of {}", g.len());
        }
    }

    #[test]
    fn sync_ignores_revisits_and_towns() {
        let g = guide();
        // Step 4 heads to the Red Vale; going back into the Grelwood (step 3's target) is a revisit.
        assert_eq!(g.target_area(2, LS).as_deref(), Some("g1_4"));
        assert_eq!(g.sync(3, "g1_4", LS), None);
        // Portalling to a town you aren't sent to yet doesn't skip ahead.
        assert_eq!(g.sync(3, "g2_town", LS), None);
    }

    #[test]
    fn conditions_respected() {
        let g = guide();
        let twink = GuideOpts { optionals: true, leaguestart: false };
        let i = g.steps.iter().position(|s| s.condition.is_some()).unwrap();
        assert!(g.step_visible(i, LS));
        assert!(!g.step_visible(i, twink));
        assert_ne!(g.normalize(i, twink), i);
    }
}
