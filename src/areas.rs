//! Zone names, levels and act numbers (data from exile-UI).

use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct Area {
    pub id: String,
    pub name: String,
    pub lvl: Option<u32>,
    pub recommendation: Option<String>,
    #[serde(skip)]
    pub act: String,
}

pub struct Areas {
    pub by_id: HashMap<String, Area>,
    /// Area IDs in data order, for the manual zone picker.
    pub order: Vec<String>,
}

/// Short act label from an area ID: "g1_4" -> "a1", "p2_1" -> "int 2".
pub fn act_of(id: &str) -> String {
    let id = id.strip_prefix("c_").unwrap_or(id);
    let mut chars = id.chars();
    match (chars.next(), chars.next()) {
        (Some('g'), Some(d)) if d.is_ascii_digit() => format!("a{d}"),
        (Some('p'), Some(d)) if d.is_ascii_digit() => format!("int {d}"),
        (Some('g'), Some('_')) => "endgame".into(),
        _ => String::new(),
    }
}

impl Areas {
    pub fn load() -> Self {
        let acts: Vec<Vec<Area>> =
            serde_json::from_str(include_str!("../assets/areas.json")).expect("bundled areas.json");
        let mut by_id = HashMap::new();
        let mut order = Vec::new();
        for act in acts {
            for mut a in act {
                a.act = act_of(&a.id);
                order.push(a.id.clone());
                by_id.insert(a.id.clone(), a);
            }
        }
        Areas { by_id, order }
    }

    pub fn get(&self, id: &str) -> Option<&Area> {
        self.by_id.get(id).or_else(|| self.by_id.get(id.strip_prefix("c_")?))
    }

    /// Display name, falling back to the raw ID.
    pub fn name(&self, id: &str) -> String {
        match self.get(id) {
            Some(a) => title_case(&a.name),
            None => id.to_string(),
        }
    }
}

pub fn title_case(s: &str) -> String {
    s.split(' ')
        .enumerate()
        .map(|(i, w)| {
            let mut c = w.chars();
            match c.next() {
                Some(f) if i == 0 || !matches!(w, "of" | "the" | "and" | "to") => {
                    f.to_uppercase().chain(c).collect()
                }
                _ => w.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loads() {
        let a = Areas::load();
        assert_eq!(a.name("g1_2"), "Clearfell");
        assert_eq!(a.get("g1_2").unwrap().act, "a1");
        assert_eq!(act_of("p2_1"), "int 2");
    }
}
