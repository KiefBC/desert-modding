//! The same menu runs in the game and in the offline preview. Only its host
//! polls and flushes stores. Settings edits go through DynModel. Trust is a live game action.
use crate::{
    config,
    dynmodel::{self, DynModel, SectionEntry},
    ini,
};
use desert_core::schema::{Field, Kind, Tab};
use desert_ui::{
    Color,
    Face::{Body, Display, Small},
    Icon, PanelPosition, Rect, Ui, HOVER, MUTED, RULE, TEXT,
};
use std::{collections::HashMap, time::Instant};

type Id = (usize, usize);
// Leave the close button at x=894 outside the draggable title bar.
const HEADER: Rect = Rect(0., 0., 890., 87.);
const BODY: Rect = Rect(262., 100., 668., 504.);
const X: f32 = 266.;
const W: f32 = 654.;
const ERROR: Color = [255, 141, 119, 255];

struct Editor {
    id: Id,
    text: String,
    offset: usize,
    select_all: bool,
}

#[derive(Default)]
pub struct Menu {
    trust: crate::trust::Panel,
    item_limits: crate::item_limits::Panel,
    position: PanelPosition,
    page: usize,
    scroll: f32,
    thumb: Option<f32>,
    limit: f32,
    drag: Option<Id>,
    editor: Option<Editor>,
    switches: HashMap<Id, f32>,
    last: Option<Instant>,
    elapsed: f32,
    hover: Option<(Id, Instant)>,
    tip: Option<String>,
}

pub fn accent(entries: &[SectionEntry]) -> Color {
    match dynmodel::ini_theme_name(entries, config::INI_SECTION) {
        Some("steel") => [147, 203, 219, 255],
        Some("splash") => [241, 133, 109, 255],
        Some("parchment") => [236, 210, 176, 255],
        Some("gilded") => [255, 216, 111, 255],
        Some("classic") => [146, 175, 244, 255],
        _ => [225, 189, 119, 255],
    }
}

impl Menu {
    pub fn dragging(&self) -> bool {
        self.drag.is_some() || self.trust.dragging()
    }
    pub fn cancel(&mut self) {
        self.trust.cancel();
        self.item_limits.cancel();
        self.position.cancel_drag();
        self.editor = None;
        self.drag = None;
        self.thumb = None;
        self.hover = None;
    }
    fn navigate(&mut self, page: usize) {
        if page != self.page {
            self.cancel();
            self.page = page;
            self.limit = 0.;
            self.scroll = 0.;
        }
    }
    /// Returns true when the host should close the menu.
    pub fn draw(&mut self, ui: &mut Ui, entries: &mut [SectionEntry], preview: bool) -> bool {
        let now = Instant::now();
        self.elapsed = self.last.map_or(1., |t| now.duration_since(t).as_secs_f32());
        self.last = Some(now);
        self.tip = None;
        if !ui.input.down {
            self.drag = None;
            self.thumb = None;
        }
        let modal = self.editor.is_some() || self.item_limits.editing();
        ui.blocked = modal;
        ui.place_panel(&mut self.position, HEADER);
        let mut close = ui.input.escape && !modal;
        let mut pages: Vec<_> = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| dynmodel::has_own_tab(e.section()))
            .map(|(i, e)| (Some(i), Tab::Section, e.ini_section()))
            .collect();
        pages.push((None, Tab::Section, "Nearby NPCs"));
        let limits_page = pages.len();
        pages.push((None, Tab::Section, "Item Limits"));
        pages.extend([(None, Tab::Settings, "Settings"), (None, Tab::Debug, "Debug")]);
        if !ui.blocked && ui.input.page != 0 {
            self.navigate(
                (self.page as i32 + ui.input.page).rem_euclid(pages.len() as i32) as usize
            );
        }
        let panel = Rect(0., 0., 960., 660.);
        ui.fill(Rect(-6., -6., 972., 672.), [0, 0, 0, 75]);
        ui.fill(panel, [24, 29, 30, 251]);
        ui.fill(Rect(0., 0., 228., 660.), [15, 21, 23, 255]);
        ui.scenery(Rect(1., 396., 226., 219.));
        ui.outline(panel, [159, 139, 99, 210]);
        ui.fill(Rect(228., 1., 1., 658.), RULE);
        ui.icon(Icon::Crest, 114., 53., 63., ui.accent);
        ui.center(Body, Rect(0., 85., 228., 23.), "DESERT TOOLING", TEXT);
        ui.fill(Rect(30., 132., 168., 1.), RULE);
        ui.icon(Icon::Diamond, 114., 132., 9., ui.accent);
        for (i, (section, tab, name)) in pages.iter().enumerate() {
            let y = 148. + i as f32 * 47.;
            let r = Rect(15., y, 198., 46.);
            if ui.clicked(r) {
                self.navigate(i);
            }
            let selected = i == self.page;
            let c = if selected {
                ui.accent
            } else if ui.hot(r) {
                TEXT
            } else {
                MUTED
            };
            if selected || ui.hot(r) {
                ui.fill(r, HOVER);
            }
            if selected {
                ui.fill(Rect(15., y + 4., 3., 38.), c);
            }
            let icon = match tab {
                Tab::Debug => Icon::Debug,
                Tab::Settings => Icon::Settings,
                _ if i == limits_page => Icon::Bag,
                _ if section.is_none() => Icon::People,
                _ if i == 0 => Icon::Leaf,
                _ => Icon::Compass,
            };
            ui.icon(icon, 44., y + 23., 26., c);
            ui.text(Body, 69., y + 23., name, c);
            if selected {
                ui.icon(Icon::Diamond, 193., y + 23., 8., c);
            }
        }
        let Some(&(section, tab, name)) = pages.get(self.page) else { return close };
        ui.text(Display, X, 53., name, TEXT);
        let grip = if self.position.moving() || ui.hot(HEADER) { ui.accent } else { MUTED };
        for x in [567., 574., 581.] {
            for y in [46., 53.] {
                ui.icon(Icon::Disc, x, y, 3., grip);
            }
        }
        let exit = Rect(894., 29., 40., 40.);
        if ui.hot(exit) {
            ui.fill(exit, HOVER);
        }
        ui.icon(Icon::Close, 914., 49., 24., MUTED);
        close |= ui.clicked(exit);
        ui.fill(Rect(X, 86., W, 1.), RULE);
        ui.fill(Rect(X, 86., 64., 1.), ui.accent);
        ui.icon(Icon::Diamond, X + 64., 86., 9., ui.accent);

        if self.page == limits_page {
            // The limit editor dims the whole panel, including the footer.
            self.footer(ui, entries, preview);
            self.item_limits.draw(ui, preview);
        } else {
            if section.is_none() && tab == Tab::Section {
                self.trust.draw(ui, preview);
            } else {
                self.body(ui, entries, section, tab);
            }
            self.footer(ui, entries, preview);
        }
        if modal && self.editor.is_some() {
            ui.blocked = false;
            self.popup(ui, entries);
        } else if let Some(tip) = &self.tip {
            let lines = ui.lines(W - 40., tip);
            let h = lines.len() as f32 * 19. + 28.;
            let top = if ui.input.pointer[1] > 330. { 105. } else { 595. - h };
            let r = Rect(X, top, W, h);
            ui.fill(r, [12, 18, 20, 255]);
            ui.outline(r, ui.accent);
            for (index, line) in lines.iter().enumerate() {
                ui.text(Small, X + 20., top + 23. + 19. * index as f32, line, TEXT);
            }
        }
        close
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        entries: &mut [SectionEntry],
        section: Option<usize>,
        tab: Tab,
    ) {
        let full = ui.clip;
        if !ui.blocked && self.drag.is_none() && self.limit > 0. {
            let height = BODY.3 * BODY.3 / (BODY.3 + self.limit);
            let top = self.scroll / self.limit * (BODY.3 - height);
            let mouse = ui.input.pointer[1] - BODY.1;
            if ui.clicked(Rect(932., BODY.1, 20., BODY.3)) {
                self.thumb = Some(if (top..top + height).contains(&mouse) {
                    mouse - top
                } else {
                    height / 2.
                });
            }
            if let Some(offset) = self.thumb {
                self.scroll = (mouse - offset) * self.limit / (BODY.3 - height);
            }
            self.scroll = (self.scroll - ui.input.wheel * 57.).clamp(0., self.limit);
        }
        ui.clip = BODY;
        let mut y = BODY.1 - self.scroll;
        for (i, entry) in entries.iter_mut().enumerate() {
            if section.is_some_and(|s| s != i) || !dynmodel::has_fields_on(entry.section(), tab) {
                continue;
            }
            if section.is_none() {
                y = heading(ui, y, entry.title());
            }
            if !entry.loaded {
                y = ui.wrapped(X, y + 14., W, "Module unavailable", ERROR);
                continue;
            }
            let DynModel { section, values } = &mut entry.store.model;
            let mut changed = false;
            if tab == Tab::Section && !section.presets.is_empty() {
                y = heading(ui, y, section.presets_label.as_deref().unwrap_or("Presets"));
                let extra = (W + 8.
                    - section.presets.iter().map(|p| ui.width(Body, &p.label)).sum::<f32>())
                    / section.presets.len() as f32;
                let mut left = X;
                for preset in &section.presets {
                    let width = ui.width(Body, &preset.label) + extra;
                    let r = Rect(left, y, width - 8., 41.);
                    left += width;
                    let selected = preset.set.iter().all(|(key, val)| {
                        section
                            .fields
                            .iter()
                            .position(|f| f.key == *key)
                            .and_then(|j| values.get(j))
                            == Some(val)
                    });
                    if ui.button(r, &preset.label, selected) {
                        changed |= dynmodel::apply_preset(section, values, preset);
                    }
                    if ui.hot(r) {
                        self.tip = preset.hint.clone();
                    }
                }
                y += 57.;
            }
            let mut half = false;
            for (j, field) in section.fields.iter().enumerate().filter(|(_, f)| f.tab == tab) {
                let compact =
                    matches!(field.kind, Kind::Bool { .. }) && ui.width(Body, &field.label) < 234.;
                if half && (!compact || field.heading.is_some()) {
                    y += 44.;
                    half = false;
                }
                if let Some(label) = &field.heading {
                    y = heading(ui, y, label);
                }
                let r =
                    Rect(X + if half { 338. } else { 0. }, y, if compact { 316. } else { W }, 44.);
                if r.intersect(BODY).is_some() {
                    let raw = values.get(j).map(String::as_str).unwrap_or_default();
                    if let Some(value) = self.field(ui, (i, j), field, raw, r) {
                        if value != raw && dynmodel::set_value(section, values, j, &value) {
                            changed = true;
                            #[cfg(all(windows, not(feature = "legacy-imgui")))]
                            if matches!(field.kind, Kind::Bool { .. }) {
                                crate::log!(
                                    "[menu] toggle [{}] {}={value}",
                                    section.ini_section,
                                    field.key
                                );
                            }
                        }
                    }
                }
                half = compact && !half;
                if !half {
                    y += 44.;
                }
            }
            if half {
                y += 44.;
            }
            if let Some(notice) = section
                .notice
                .as_deref()
                .filter(|_| tab == Tab::Section || dynmodel::shows_notice_on(section, tab))
            {
                y = ui.wrapped(X, y + 22., W, notice, MUTED);
            }
            if changed {
                entry.store.touch();
            }
            y += 18.;
        }
        self.limit = (y + self.scroll - BODY.1 - BODY.3).max(0.);
        self.scroll = self.scroll.min(self.limit);
        ui.clip = full;
        if self.limit > 0. {
            let h = BODY.3 * BODY.3 / (BODY.3 + self.limit);
            ui.fill(Rect(941., BODY.1, 2., BODY.3), RULE);
            ui.fill(Rect(940., BODY.1 + (BODY.3 - h) * self.scroll / self.limit, 4., h), ui.accent);
        }
    }

    fn footer(&mut self, ui: &mut Ui, entries: &[SectionEntry], preview: bool) {
        ui.fill(Rect(1., 612., 958., 1.), RULE);
        ui.center(Small, Rect(0., 612., 228., 48.), "ESC    /    Close", MUTED);
        let state = dynmodel::file_state(entries);
        let status = if preview {
            "Preview   ·   Changes stay in memory".into()
        } else {
            state.label(config::INI_NAME)
        };
        ui.icon(Icon::Diamond, X + 4., 636., 9., ui.accent);
        ui.text(
            Small,
            X + 20.,
            636.,
            &status,
            if !preview && state.tooltip().is_some() { ERROR } else { MUTED },
        );
        let info = desert_core::telemetry::read().map_or_else(
            || "Tab   /   Next page".into(),
            |p| format!("X {:.1}    Y {:.1}    Z {:.1}", p.x, p.y, p.z),
        );
        ui.text(Small, X + W - ui.width(Small, &info), 636., &info, MUTED);
        if !preview && ui.hot(Rect(X, 615., 400., 40.)) {
            self.tip = state.tooltip().map(str::to_string);
        }
    }

    fn field(&mut self, ui: &mut Ui, id: Id, field: &Field, raw: &str, r: Rect) -> Option<String> {
        let Rect(x, y, w, h) = r;
        let right = x + w;
        let cy = y + h / 2.;
        if ui.hot(r) {
            ui.fill(r, HOVER);
            if let Some((_, time)) = self.hover.filter(|(key, _)| *key == id) {
                if time.elapsed().as_millis() > 650 && self.drag.is_none() {
                    self.tip = field.help.clone();
                }
            } else {
                self.hover = Some((id, Instant::now()));
            }
        } else if self.hover.is_some_and(|(key, _)| key == id) {
            self.hover = None;
        }
        ui.fill(Rect(x, y + h - 1., w, 1.), RULE);
        ui.text(Body, x + 9., cy, &field.label, TEXT);
        let value = Rect(right - 105., y + 5., 100., 34.);
        let slider = Rect(right - 326., y + 5., 202., 34.);
        let mut label = raw.to_owned();
        let mut dragged = None;
        let mut picker = false;
        match &field.kind {
            Kind::Bool { .. } => {
                let clicked = ui.clicked(r);
                let on = dynmodel::as_bool(raw) ^ clicked;
                let target = if on { 1. } else { 0. };
                let progress = self.switches.entry(id).or_insert(target);
                *progress += (target - *progress) * (self.elapsed * 18.).min(1.);
                ui.switch(right - 30., cy, on, *progress);
                return clicked.then(|| if on { "1".into() } else { "0".into() });
            }
            Kind::Int { min, max, step, slider: use_bar, format, .. } => {
                let current = dynmodel::as_int(&field.kind, raw);
                if *use_bar {
                    if ui.clicked(slider) {
                        self.drag = Some(id);
                    }
                    let span = (*max as f64 - *min as f64).max(1.);
                    if let Some(t) = ui.slider(
                        slider,
                        ((current as f64 - *min as f64) / span) as f32,
                        self.drag == Some(id),
                    ) {
                        label = (*min as f64 + span * t as f64).round().to_string();
                        dragged = Some(label.clone());
                    }
                    if let Some(fmt) = format {
                        label = fmt.replace("%d", &label).replace("%%", "%");
                    }
                } else {
                    for (k, s) in [(-1, "−"), (1, "+")] {
                        let b =
                            Rect(right - 204. + if k == 1 { 46. } else { 0. }, y + 6., 39., 32.);
                        if ui.button(b, s, false) {
                            return Some(
                                current
                                    .saturating_add(step.saturating_mul(k))
                                    .clamp(*min, *max)
                                    .to_string(),
                            );
                        }
                    }
                }
            }
            Kind::Float { min, max, format, .. } => {
                let current = dynmodel::as_float(&field.kind, raw);
                let span = (*max - *min).max(f32::EPSILON);
                if ui.clicked(slider) {
                    self.drag = Some(id);
                }
                if let Some(t) = ui.slider(slider, (current - min) / span, self.drag == Some(id)) {
                    let mut v = min + span * t;
                    if field.key == "Scale" && v < config::SCALE_MIN {
                        v = 0.;
                    }
                    let digits = match format.as_deref() {
                        Some("%.1f m") => 1,
                        Some("%.2f") => 2,
                        _ => 0,
                    };
                    let n = format!("{v:.digits$}").parse::<f32>().ok()?;
                    dragged = field.kind.normalize(&n.clamp(*min, *max).to_string());
                    if let Some(value) = &dragged {
                        label.clone_from(value);
                    }
                }
                if let Some((_, unit)) = format.as_deref().and_then(|s| s.split_once(' ')) {
                    label = format!("{label} {unit}");
                }
            }
            Kind::Choice { .. } | Kind::Key { .. } => {
                picker = true;
            }
        }
        let area = if picker { Rect(right - 218., y + 5., 211., 34.) } else { value };
        if picker {
            ui.icon(Icon::Arrow, right - 22., cy, 15., ui.accent);
        }
        if ui.button(area, &label, false) {
            let offset = if matches!(field.kind, Kind::Key { .. }) {
                dynmodel::key_index(raw).saturating_sub(3)
            } else {
                0
            };
            self.editor = Some(Editor { id, text: raw.into(), offset, select_all: true });
            self.hover = None;
        }
        dragged
    }

    fn popup(&mut self, ui: &mut Ui, entries: &mut [SectionEntry]) {
        let Some(mut edit) = self.editor.take() else { return };
        let (i, j) = edit.id;
        let Some(entry) = entries.get_mut(i) else { return };
        let Some(field) = entry.section().fields.get(j) else { return };
        let panel = Rect(260., 124., 440., 412.);
        if ui.input.escape || (ui.input.pressed && !panel.contains(ui.input.pointer)) {
            return;
        }
        ui.fill(Rect(0., 0., 960., 660.), [0, 0, 0, 136]);
        ui.fill(panel, [23, 31, 33, 255]);
        ui.outline(panel, ui.accent);
        ui.text(Body, 287., 163., &field.label, TEXT);
        if ui.button(Rect(638., 145., 38., 34.), "×", false) {
            return;
        }
        let options: Vec<&str> = match &field.kind {
            Kind::Key { .. } => ini::key_names().to_vec(),
            Kind::Choice { options, .. } => options.iter().map(String::as_str).collect(),
            _ => Vec::new(),
        };
        let mut result = None;
        if options.is_empty() {
            let mut numeric = ui.input.text.chars()
                .filter(|c| c.is_ascii_digit() || ".-".contains(*c))
                .peekable();
            if ui.input.backspace || numeric.peek().is_some() {
                if edit.select_all {
                    edit.text.clear();
                    edit.select_all = false;
                }
                if ui.input.backspace {
                    edit.text.pop();
                }
                for c in numeric {
                    if edit.text.len() < 16 {
                        edit.text.push(c);
                    }
                }
            }
            let bounds = match field.kind {
                Kind::Float { min, max, .. } => format!("{min} – {max}"),
                Kind::Int { min, max, .. } => format!("{min} – {max}"),
                _ => String::new(),
            };
            ui.text(Body, 290., 232., &format!("Enter a value   ·   {bounds}"), MUTED);
            let valid = field.kind.normalize(&edit.text).filter(|s| {
                field.key != "Scale"
                    || s == "0"
                    || s.parse::<f32>().is_ok_and(|v| v >= config::SCALE_MIN)
            });
            let box_r = Rect(290., 265., 380., 54.);
            ui.outline(box_r, if valid.is_some() { ui.accent } else { ERROR });
            if edit.select_all {
                ui.fill(box_r, HOVER);
            }
            ui.center(Body, box_r, &edit.text, TEXT);
            if ui.button(Rect(290., 358., 380., 46.), "Apply", true) || ui.input.enter {
                result = valid;
            }
        } else {
            let end = options.len().saturating_sub(7);
            let movement = (-ui.input.wheel * 3.).round() as isize;
            edit.offset = edit.offset.saturating_add_signed(movement).min(end);
            for (n, option) in options.iter().skip(edit.offset).take(7).enumerate() {
                if ui.button(
                    Rect(288., 198. + n as f32 * 41., 384., 37.),
                    option,
                    edit.text.eq_ignore_ascii_case(option),
                ) {
                    result = Some(option.to_string());
                }
            }
            if end > 0 {
                ui.text(
                    Small,
                    288.,
                    509.,
                    &format!(
                        "Scroll for more   ·   {}–{} of {}",
                        edit.offset + 1,
                        edit.offset + 7,
                        options.len()
                    ),
                    MUTED,
                );
            }
        }
        if let Some(raw) = result {
            if entry.store.model.set(j, &raw) {
                entry.store.touch();
            }
        } else {
            self.editor = Some(edit);
        }
    }
}

fn heading(ui: &mut Ui, y: f32, label: &str) -> f32 {
    let title = label.trim_end_matches(':').to_uppercase();
    ui.text(Small, X + 1., y + 23., &title, ui.accent);
    let left = X + ui.width(Small, &title) + 16.;
    ui.fill(Rect(left, y + 23., X + W - left, 1.), RULE);
    y + 43.
}
