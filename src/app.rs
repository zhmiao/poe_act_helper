use crate::areas::Areas;
use crate::guide::{Guide, GuideOpts, Piece};
use crate::layouts::{self, Candidate, DownloadStatus, LayoutIndex, Op, ZoneState};
use crate::log::{self, AreaInfo, LogEvent, LogTail};
use crate::settings::{self, Settings};
use eframe::egui;
use egui::{Color32, RichText, Sense, TextureHandle, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

enum Action {
    Pick(String),
    Reject(String),
    Back,
    Reset,
    Op(String, Op),
}

pub struct App {
    s: Settings,
    areas: Areas,
    guide: Guide,
    layouts_dir: PathBuf,
    layouts: LayoutIndex,
    tail: Option<LogTail>,
    log_error: Option<String>,
    current: Option<AreaInfo>,
    character: Option<(String, String, u32)>,
    /// zone -> (seed it was decoded for, picks)
    zone_states: HashMap<String, (u64, ZoneState)>,
    preview_zone: Option<String>,
    textures: HashMap<String, (TextureHandle, Vec2)>,
    download: Arc<Mutex<DownloadStatus>>,
    remote_version: Arc<Mutex<Option<u32>>>,
    show_settings: bool,
    log_path_edit: String,
    last_manual: Instant,
    last_poll: Instant,
    applied_on_top: Option<bool>,
}

impl App {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let s = Settings::load();
        let layouts_dir = settings::dirs().1.join("layouts");
        let hint_keys = crate::embedded::HINTS.iter().map(|(k, _)| k.replace('_', " ")).collect();
        let mut app = App {
            areas: Areas::load(),
            guide: Guide::load(hint_keys),
            layouts: LayoutIndex::scan(&layouts_dir),
            layouts_dir,
            tail: None,
            log_error: None,
            current: None,
            character: None,
            zone_states: HashMap::new(),
            preview_zone: None,
            textures: HashMap::new(),
            download: Default::default(),
            remote_version: Default::default(),
            show_settings: false,
            log_path_edit: String::new(),
            last_manual: Instant::now() - Duration::from_secs(60),
            last_poll: Instant::now() - Duration::from_secs(60),
            applied_on_top: None,
            s,
        };
        if app.s.log_path.is_none() {
            app.s.log_path = log::detect_log_path();
        }
        app.log_path_edit = app.s.log_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        app.open_log();
        app.s.guide_step = app.guide.normalize(app.s.guide_step, app.opts());

        // Check online for newer layouts in the background (read-only request).
        let rv = app.remote_version.clone();
        std::thread::spawn(move || {
            if let Ok(v) = layouts::remote_version() {
                *rv.lock().unwrap() = Some(v);
            }
        });
        app
    }

    fn opts(&self) -> GuideOpts {
        GuideOpts { optionals: self.s.optionals, leaguestart: self.s.leaguestart }
    }

    fn open_log(&mut self) {
        self.tail = None;
        let Some(p) = self.s.log_path.clone() else {
            self.log_error = Some("Client.txt not found. Set its path in Settings.".into());
            return;
        };
        match LogTail::open(&p) {
            Ok((tail, events)) => {
                self.tail = Some(tail);
                self.log_error = None;
                for e in events {
                    self.handle_event(e, false);
                }
                // Catch the guide up to the zone you're in now, in case you
                // played while the app was closed.
                if let Some(a) = self.current.clone() {
                    if self.s.auto_advance {
                        let o = self.opts();
                        let step = self.guide.normalize(self.s.guide_step, o);
                        if let Some(step) = self.guide.sync(step, &a.id, o) {
                            self.s.guide_step = step;
                            self.s.save();
                        }
                    }
                }
            }
            Err(e) => self.log_error = Some(format!("Can't read {}: {e}", p.display())),
        }
    }

    fn handle_event(&mut self, e: LogEvent, live: bool) {
        match e {
            LogEvent::CharLevel { name, class, level } => self.character = Some((name, class, level)),
            LogEvent::Area(a) => {
                if let Some(key) = self.layouts.zone_key(&a.id).or_else(|| Some(a.id.clone())) {
                    let entry = self.zone_states.entry(key).or_insert((a.seed, ZoneState::default()));
                    if entry.0 != a.seed {
                        // New instance of the zone: its layout may differ, start over.
                        *entry = (a.seed, ZoneState::default());
                    }
                }
                if live {
                    self.preview_zone = None;
                    let o = self.opts();
                    if self.s.auto_advance && self.last_manual.elapsed() > Duration::from_secs(2) {
                        if let Some(step) = self.guide.sync(self.s.guide_step, &a.id, o) {
                            self.s.guide_step = step;
                            self.s.save();
                        }
                    }
                }
                self.current = Some(a);
            }
        }
    }

    fn poll_log(&mut self) {
        if self.last_poll.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.last_poll = Instant::now();
        let Some(tail) = self.tail.as_mut() else { return };
        match tail.poll() {
            Ok(events) => {
                for e in events {
                    self.handle_event(e, true);
                }
            }
            Err(e) => self.log_error = Some(format!("Log read error: {e}")),
        }
    }

    fn shown_zone(&self) -> Option<String> {
        self.preview_zone.clone().or_else(|| self.current.as_ref().map(|a| a.id.clone()))
    }

    fn current_act(&self) -> String {
        self.current.as_ref().map(|a| crate::areas::act_of(&a.id)).unwrap_or_default()
    }

    fn texture(&mut self, ctx: &egui::Context, key: &str, load: impl FnOnce() -> Option<image::DynamicImage>) -> Option<(TextureHandle, Vec2)> {
        if let Some(t) = self.textures.get(key) {
            return Some(t.clone());
        }
        let img = load()?.to_rgba8();
        let size = [img.width() as usize, img.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
        let tex = ctx.load_texture(key, color, egui::TextureOptions::LINEAR);
        let v = (tex, Vec2::new(size[0] as f32, size[1] as f32));
        self.textures.insert(key.to_string(), v.clone());
        Some(v)
    }

    fn file_texture(&mut self, ctx: &egui::Context, path: &Path, ops: &[Op]) -> Option<(TextureHandle, Vec2)> {
        let key = format!("{}|{:?}", path.display(), ops);
        let p = path.to_path_buf();
        let ops = ops.to_vec();
        self.texture(ctx, &key, move || image::open(&p).ok().map(|i| layouts::apply_ops(i, &ops)))
    }

    fn embedded_texture(&mut self, ctx: &egui::Context, set: &str, name: &str) -> Option<(TextureHandle, Vec2)> {
        let list = if set == "icon" { crate::embedded::ICONS } else { crate::embedded::HINTS };
        let bytes = list.iter().find(|(k, _)| *k == name)?.1;
        self.texture(ctx, &format!("{set}:{name}"), || image::load_from_memory(bytes).ok())
    }

    // ---------------- UI ----------------

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            match &self.current {
                Some(a) => {
                    let name = self.areas.name(&a.id);
                    let act = crate::areas::act_of(&a.id);
                    ui.label(RichText::new(name).strong().size(18.0).color(Color32::from_rgb(0xFE, 0xC0, 0x76)));
                    ui.label(format!("{act}  ·  area level {}  ·  {}", a.level, a.id));
                }
                None => {
                    ui.label(RichText::new("No zone yet").strong().size(18.0));
                    ui.label("Enter a zone in game and it will show up here.");
                }
            }
            if let Some((name, class, lvl)) = &self.character {
                ui.separator();
                ui.label(format!("{name} ({class}) level {lvl}"));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("⚙ Settings").clicked() {
                    self.show_settings = !self.show_settings;
                }
                if ui.checkbox(&mut self.s.always_on_top, "On top").changed() {
                    self.s.save();
                }
                if ui.checkbox(&mut self.s.show_guide, "Guide").changed() {
                    self.s.save();
                }
            });
        });
        if let Some(err) = &self.log_error {
            ui.colored_label(Color32::from_rgb(0xFF, 0x80, 0x80), err);
        }
    }

    fn guide_panel(&mut self, ui: &mut egui::Ui) {
        let o = self.opts();
        let n = self.guide.len();
        ui.horizontal(|ui| {
            ui.heading("Leveling guide");
        });
        ui.horizontal(|ui| {
            if ui.button("◀").on_hover_text("Previous step").clicked() {
                self.s.guide_step = self.guide.prev(self.s.guide_step, o);
                self.last_manual = Instant::now();
                self.s.save();
            }
            ui.label(format!("Step {} / {}", self.s.guide_step + 1, n));
            if ui.button("▶").on_hover_text("Next step").clicked() {
                self.s.guide_step = self.guide.next(self.s.guide_step, o);
                self.last_manual = Instant::now();
                self.s.save();
            }
            if let Some(area) = self.current.as_ref().map(|a| a.id.clone()) {
                if ui
                    .button("Jump to my zone")
                    .on_hover_text("Skip ahead to the next step that ends in the zone you're in")
                    .clicked()
                {
                    if let Some(i) = self.guide.find_step_for_area(self.s.guide_step, &area, o) {
                        self.s.guide_step = i;
                        self.last_manual = Instant::now();
                        self.s.save();
                    }
                }
            }
        });
        if let Some(t) = self.guide.target_area(self.s.guide_step, o) {
            let mut txt = format!("Next: {}", self.areas.name(&t));
            if let Some(a) = self.areas.get(&t) {
                if let Some(l) = a.lvl {
                    txt.push_str(&format!("  ·  area level {l}"));
                }
                if let Some(r) = &a.recommendation {
                    txt.push_str(&format!("  ·  suggested char level {r}"));
                }
            }
            ui.label(RichText::new(txt).small().weak());
        }
        ui.separator();

        let lines = self.guide.render(self.s.guide_step, o, &self.areas, &self.current_act());
        let bullets = lines.iter().filter(|l| !l.hint).count() > 1;
        let ctx = ui.ctx().clone();
        egui::ScrollArea::vertical().id_salt("guide").show(ui, |ui| {
            for line in &lines {
                let size = if line.hint { 13.0 } else { 16.0 };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if line.hint {
                        ui.add_space(18.0);
                    } else if bullets {
                        ui.label(RichText::new(if line.optional { "+" } else { "•" }).size(size).color(Color32::GRAY));
                    }
                    for p in &line.pieces {
                        match p {
                            Piece::Text(t, c) => {
                                ui.label(RichText::new(t).size(size).color(*c));
                            }
                            Piece::Icon(name) => {
                                if let Some((tex, sz)) = self.embedded_texture(&ctx, "icon", name) {
                                    let h = size + 2.0;
                                    ui.image((tex.id(), Vec2::new(sz.x / sz.y * h, h)));
                                } else {
                                    ui.label(RichText::new(format!("[{name}]")).size(size).weak());
                                }
                            }
                        }
                    }
                });
            }

            let hints = self.guide.hints_in_step(self.s.guide_step, o);
            if !hints.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Hints").strong());
                let w = ui.available_width();
                for h in hints {
                    if let Some((tex, sz)) = self.embedded_texture(&ctx, "hint", &h.replace(' ', "_")) {
                        ui.label(RichText::new(&h).color(Color32::from_rgb(0, 0xFF, 0xFF)));
                        ui.image((tex.id(), Vec2::new(w, sz.y * w / sz.x)));
                    }
                }
            }
        });
    }

    fn layouts_panel(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let status = self.download.lock().unwrap().clone();
        if status.finished {
            self.layouts = LayoutIndex::scan(&self.layouts_dir);
            self.textures.retain(|k, _| !k.contains('|'));
            self.download.lock().unwrap().finished = false;
        }

        ui.horizontal_wrapped(|ui| {
            ui.heading("Zone layouts");
            // Manual zone picker, also handy for trying the app without the game.
            let shown = self.shown_zone();
            let label = shown.as_deref().map(|z| self.areas.name(z)).unwrap_or_else(|| "pick a zone".into());
            let mut zones: Vec<String> = self.layouts.zones.keys().cloned().collect();
            zones.sort_by_key(|z| {
                let pos = self.areas.order.iter().position(|o| o == z).unwrap_or(usize::MAX);
                (crate::areas::act_of(z), pos, z.clone())
            });
            egui::ComboBox::from_id_salt("zone_pick").selected_text(label).show_ui(ui, |ui| {
                for z in zones {
                    let text = format!("{} · {}  ({z})", crate::areas::act_of(&z), self.areas.name(&z));
                    if ui.selectable_label(shown.as_deref() == Some(z.as_str()), text).clicked() {
                        self.zone_states.entry(z.clone()).or_insert((0, ZoneState::default()));
                        self.preview_zone = Some(z);
                    }
                }
            });
            if self.preview_zone.is_some() && ui.button("Back to my zone").clicked() {
                self.preview_zone = None;
            }
        });

        if self.layouts.count() == 0 {
            ui.add_space(20.0);
            ui.label("Zone layout images aren't downloaded yet (about 13 MB, from exile-UI's GitHub).");
            self.download_button(ui, &status);
            return;
        }

        let Some(area) = self.shown_zone() else {
            ui.label("Waiting for you to enter a zone.");
            return;
        };
        let Some(zone) = self.layouts.zone_key(&area) else {
            let act = crate::areas::act_of(&area);
            if matches!(act.as_str(), "a5" | "a6") {
                ui.label(format!(
                    "No layouts for {}: exile-UI hasn't made layouts for acts 5 and 6 yet. \
                     The app checks for new layouts each time it starts, so use Settings > Update layouts once they're out.",
                    self.areas.name(&area)
                ));
            } else {
                ui.label(format!("No layouts for {}. Towns and some zones don't need one.", self.areas.name(&area)));
            }
            return;
        };

        let mut actions = Vec::new();
        let mut st = self.zone_states.get(&zone).map(|e| e.1.clone()).unwrap_or_default();
        let cands = layouts::candidates(&self.layouts, &zone, &mut st);

        ui.horizontal_wrapped(|ui| {
            if st.depth() > 0 && ui.button("⬅ Back").on_hover_text("Backspace").clicked() {
                actions.push(Action::Back);
            }
            if !st.is_default() && ui.button("Reset zone").on_hover_text("Esc").clicked() {
                actions.push(Action::Reset);
            }
            if st.depth() > 0 {
                ui.label(format!("Decoding layout {}", st.subzone.replace('_', " › ")));
            }
            ui.separator();
            ui.label("Size");
            if ui.add(egui::Slider::new(&mut self.s.layout_scale, 0.2..=1.5).step_by(0.05)).changed() {
                self.s.save();
            }
            if ui.checkbox(&mut self.s.horizontal, "Side by side").changed() {
                self.s.save();
            }
            if ui.checkbox(&mut self.s.show_legend, "Legend").changed() {
                self.s.save();
            }
        });
        let choices = cands.iter().filter(|c| !c.info).count();
        let any_children = cands.iter().any(|c| c.has_children);
        ui.label(
            RichText::new(if choices > 1 || any_children {
                "Left-click or press 1-9 for the layout you see. Right-click to rule one out. Pictures with ▼ have a deeper choice."
            } else {
                "This is your layout."
            })
            .small()
            .weak(),
        );
        ui.separator();

        // Number keys / back / reset while this window has focus.
        if !ctx.egui_wants_keyboard_input() {
            ctx.input(|i| {
                let keys = [
                    egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5,
                    egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9,
                ];
                for (n, k) in keys.iter().enumerate() {
                    if i.key_pressed(*k) {
                        if let Some(c) = cands.iter().find(|c| c.number == Some(n + 1)) {
                            actions.push(Action::Pick(c.variant.clone()));
                        }
                    }
                }
                if i.key_pressed(egui::Key::Backspace) && st.depth() > 0 {
                    actions.push(Action::Back);
                }
                if i.key_pressed(egui::Key::Escape) {
                    actions.push(Action::Reset);
                }
            });
        }

        let scale = self.s.layout_scale;
        let horizontal = self.s.horizontal;
        egui::ScrollArea::vertical().id_salt("layouts").show(ui, |ui| {
            // Lay pictures out in rows that fit the window (or one column).
            let avail = ui.available_width();
            let gap = ui.spacing().item_spacing.x;
            let mut rows: Vec<Vec<&Candidate>> = vec![Vec::new()];
            let mut row_w = 0.0;
            for c in &cands {
                let ops = st.ops.get(&c.variant).cloned().unwrap_or_default();
                let w = self
                    .file_texture(&ctx, &c.path, &ops)
                    .map(|(_, sz)| sz.x * scale * if c.info { 0.66 } else { 1.0 })
                    .unwrap_or(200.0);
                let last = rows.last_mut().unwrap();
                if !last.is_empty() && (!horizontal || row_w + gap + w > avail) {
                    rows.push(Vec::new());
                    row_w = 0.0;
                }
                rows.last_mut().unwrap().push(c);
                row_w += w + gap;
            }
            for row in rows {
                ui.horizontal_top(|ui| {
                    for c in row {
                        self.candidate(ui, &ctx, &zone, c, &st, scale, choices, &mut actions);
                    }
                });
            }
            if self.s.show_legend {
                if let Some(p) = self.layouts.explanation.clone() {
                    if let Some((tex, sz)) = self.file_texture(&ctx, &p, &[]) {
                        ui.image((tex.id(), sz * scale * 0.6));
                    }
                }
            }
        });

        for a in actions {
            match a {
                Action::Pick(v) => layouts::pick(&self.layouts, &zone, &mut st, &v),
                Action::Reject(v) => layouts::reject(&mut st, &v),
                Action::Back => layouts::back(&mut st),
                Action::Reset => st = ZoneState::default(),
                Action::Op(v, op) => layouts::add_op(&mut st, &v, op),
            }
        }
        let seed = self.zone_states.get(&zone).map(|e| e.0).unwrap_or(0);
        self.zone_states.insert(zone, (seed, st));
    }

    #[allow(clippy::too_many_arguments)]
    fn candidate(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        zone: &str,
        c: &Candidate,
        st: &ZoneState,
        scale: f32,
        choices: usize,
        actions: &mut Vec<Action>,
    ) {
        let ops = st.ops.get(&c.variant).cloned().unwrap_or_default();
        let Some((tex, sz)) = self.file_texture(ctx, &c.path, &ops) else {
            ui.label(format!("Can't load {}", c.path.display()));
            return;
        };
        let size = sz * scale * if c.info { 0.66 } else { 1.0 };
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                match c.number {
                    Some(n) if choices > 1 || c.has_children => {
                        ui.label(RichText::new(format!("{n}{}", if c.has_children { " ▼" } else { "" })).strong().size(18.0));
                    }
                    _ => {
                        ui.label(RichText::new(if c.info { "info" } else { "" }).weak());
                    }
                }
                if !c.info && layouts::can_transform(zone, &c.variant) {
                    let v = &c.variant;
                    if ui.small_button("⟲").on_hover_text("Rotate left").clicked() {
                        actions.push(Action::Op(v.clone(), Op::Rotate(-90)));
                    }
                    if ui.small_button("⟳").on_hover_text("Rotate right").clicked() {
                        actions.push(Action::Op(v.clone(), Op::Rotate(90)));
                    }
                    if ui.small_button("↔").on_hover_text("Flip left/right").clicked() {
                        actions.push(Action::Op(v.clone(), Op::FlipH));
                    }
                    if ui.small_button("↕").on_hover_text("Flip up/down").clicked() {
                        actions.push(Action::Op(v.clone(), Op::FlipV));
                    }
                }
            });
            let resp = ui.add(egui::Image::new((tex.id(), size)).sense(Sense::click()));
            if !c.info {
                if resp.clicked() && (choices > 1 || c.has_children) {
                    actions.push(Action::Pick(c.variant.clone()));
                }
                if resp.secondary_clicked() && choices > 1 {
                    actions.push(Action::Reject(c.variant.clone()));
                }
            }
        });
    }

    fn download_button(&mut self, ui: &mut egui::Ui, status: &DownloadStatus) {
        if status.running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Downloading layouts… {}/{}", status.done, status.total));
            });
        } else {
            let local = layouts::local_version(&self.layouts_dir);
            let remote = *self.remote_version.lock().unwrap();
            let label = match (local, remote) {
                (None, _) => "Download zone layouts".to_string(),
                (Some(l), Some(r)) if r > l => format!("Update layouts (v{l} → v{r})"),
                (Some(l), _) => format!("Re-check layouts (have v{l})"),
            };
            if ui.button(label).clicked() {
                *self.download.lock().unwrap() = DownloadStatus { running: true, ..Default::default() };
                let dir = self.layouts_dir.clone();
                let st = self.download.clone();
                std::thread::spawn(move || layouts::download(dir, st));
            }
            if !status.message.is_empty() {
                ui.label(&status.message);
            }
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_settings;
        egui::Window::new("Settings").open(&mut open).resizable(true).default_width(520.0).show(ctx, |ui| {
            ui.heading("Game log (Client.txt)");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.log_path_edit).desired_width(360.0));
                if ui.button("Browse…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Client log", &["txt"]).pick_file() {
                        self.log_path_edit = p.display().to_string();
                    }
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Use this path").clicked() {
                    self.s.log_path = Some(PathBuf::from(self.log_path_edit.trim()));
                    self.s.save();
                    self.open_log();
                }
                if ui.button("Find automatically").clicked() {
                    if let Some(p) = log::detect_log_path() {
                        self.log_path_edit = p.display().to_string();
                        self.s.log_path = Some(p);
                        self.s.save();
                        self.open_log();
                    } else {
                        self.log_error = Some("Couldn't find Client.txt in the usual places.".into());
                    }
                }
            });
            ui.label(
                RichText::new("It's in the game folder under logs\\Client.txt, e.g. Steam\\steamapps\\common\\Path of Exile 2\\logs.")
                    .small()
                    .weak(),
            );

            ui.separator();
            ui.heading("Leveling guide");
            let mut changed = false;
            changed |= ui.checkbox(&mut self.s.leaguestart, "League start (fresh economy)").changed();
            changed |= ui.checkbox(&mut self.s.optionals, "Show optional steps").changed();
            changed |= ui
                .checkbox(&mut self.s.auto_advance, "Advance automatically when I enter the next zone")
                .changed();
            if ui.button("Restart guide from the beginning").clicked() {
                self.s.guide_step = 0;
                changed = true;
            }
            if changed {
                self.s.guide_step = self.guide.normalize(self.s.guide_step, self.opts());
                self.s.save();
            }

            ui.separator();
            ui.heading("Zone layouts");
            ui.label(format!("{} images in {}", self.layouts.count(), self.layouts_dir.display()));
            let status = self.download.lock().unwrap().clone();
            self.download_button(ui, &status);
            if ui.button("Reset all zones").clicked() {
                self.zone_states.clear();
            }

            ui.separator();
            ui.label(
                RichText::new("Layouts, guide and icons come from exile-UI by Lailloken (MIT license).").small().weak(),
            );
        });
        self.show_settings = open;
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_log();
        if self.applied_on_top != Some(self.s.always_on_top) {
            let level = if self.s.always_on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            self.applied_on_top = Some(self.s.always_on_top);
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        if self.s.show_guide {
            egui::Panel::left("guide")
                .resizable(true)
                .default_size(400.0)
                .min_size(250.0)
                .show(ui, |ui| self.guide_panel(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| self.layouts_panel(ui));
        if self.show_settings {
            self.settings_window(&ctx);
        }
    }

    fn on_exit(&mut self) {
        self.s.save();
    }
}
