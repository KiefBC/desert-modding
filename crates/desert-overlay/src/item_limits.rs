//! Per-item bag limits. Both frontends use the same picker, draft and explicit
//! save action. The preview owns its sample rules and never touches the store.
use desert_core::{limit_items::ITEMS, limits};
use desert_ui::{
    Face::{Body, Small},
    Icon, Rect, Ui, HOVER, MUTED, RULE, TEXT,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};

const PER_PAGE: usize = 7;
const SCOPE: &str =
    "Auto gather stops at each bag limit. Loose items, carcasses and bodies are unaffected.";
const HELP: &str = "Set 0 to skip an item. Remove the limit for unlimited gathering.";
const SEARCH: &str = "Search by item name or ID";
const INVALID: &str = "Enter a whole number from 0 to 999,999,999.";

struct Item {
    key: u32,
    name: &'static str,
    search: String,
}

fn catalog() -> &'static [Item] {
    static ITEMS_BY_NAME: OnceLock<Vec<Item>> = OnceLock::new();
    ITEMS_BY_NAME.get_or_init(|| {
        let mut items: Vec<_> = ITEMS
            .iter()
            .map(|&(key, name)| Item { key, name, search: format!("{name} {key}").to_lowercase() })
            .collect();
        items.sort_unstable_by_key(|item| item.name);
        items
    })
}

#[derive(Clone)]
struct Snapshot {
    rules: Arc<BTreeMap<u32, u32>>,
    counts: Option<Arc<BTreeMap<u32, u64>>>,
}

impl Snapshot {
    fn quantity(&self, key: u32) -> Option<u64> {
        self.counts.as_ref().map(|bag| bag.get(&key).copied().unwrap_or(0))
    }

    fn bag(&self, key: u32) -> String {
        self.quantity(key).map_or_else(|| "—".into(), |n| n.to_string())
    }

    fn cap(&self, key: u32) -> String {
        match self.rules.get(&key) {
            None => "Unlimited".into(),
            Some(0) => "Skip".into(),
            Some(n) => n.to_string(),
        }
    }
}

struct Draft {
    item: &'static Item,
    text: String,
    select_all: bool,
    error: Option<String>,
}

impl Draft {
    fn value(&self) -> Option<u32> {
        self.text.parse().ok().filter(|&n| n <= limits::MAX_LIMIT)
    }

    fn message(&self) -> Option<&str> {
        self.error.as_deref().or_else(|| self.value().is_none().then_some(INVALID))
    }

    fn effect(&self, view: &Snapshot) -> String {
        let Some(cap) = self.value() else { return String::new() };
        if cap == 0 {
            return "Auto gather will skip this item.".into();
        }
        let Some(held) = view.quantity(self.item.key) else {
            return "Bag counts unavailable".into();
        };
        match limits::remaining(cap, held) {
            0 => format!("Auto gather will resume below {cap}."),
            remaining => format!("Room for {remaining} more before auto gather stops."),
        }
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    query: String,
    searching: bool,
    saved_only: bool,
    page: usize,
    draft: Option<Draft>,
    demo: Option<Snapshot>,
}

impl Panel {
    pub(crate) fn editing(&self) -> bool {
        self.draft.is_some()
    }

    pub(crate) fn cancel(&mut self) {
        self.searching = false;
        self.draft = None;
    }

    fn snapshot(&mut self, preview: bool) -> Snapshot {
        if preview {
            return self
                .demo
                .get_or_insert_with(|| Snapshot {
                    rules: Arc::new(BTreeMap::from([(757002, 100), (1001198, 50)])),
                    counts: Some(Arc::new(BTreeMap::from([(757002, 99), (1001198, 50)]))),
                })
                .clone();
        }
        Snapshot { rules: limits::rules(), counts: limits::counts() }
    }

    fn matches(&self, view: &Snapshot) -> Vec<&'static Item> {
        let query = self.query.trim().to_lowercase();
        // Keep previously configured items together at the top.
        let mut saved = Vec::new();
        let mut others = Vec::new();
        for item in catalog().iter().filter(|item| item.search.contains(&query)) {
            if view.rules.contains_key(&item.key) {
                saved.push(item);
            } else if !self.saved_only {
                others.push(item);
            }
        }
        saved.extend(others);
        saved
    }

    fn range(&mut self, count: usize, step: isize) -> String {
        self.page = self.page.saturating_add_signed(step).min(count.saturating_sub(1) / PER_PAGE);
        let start = self.page * PER_PAGE;
        if count == 0 {
            return "No matching items".into();
        }
        format!("{}–{} of {count}", start + 1, (start + PER_PAGE).min(count))
    }

    fn edit(&mut self, item: &'static Item, view: &Snapshot) {
        self.searching = false;
        let value = view.rules.get(&item.key).copied().unwrap_or(100);
        self.draft = Some(Draft { item, text: value.to_string(), select_all: true, error: None });
    }

    fn save(&mut self, remove: bool, preview: bool) {
        let Some(draft) = &mut self.draft else { return };
        let key = draft.item.key;
        let cap = if remove {
            None
        } else if let Some(value) = draft.value() {
            Some(value)
        } else {
            draft.error = Some(INVALID.into());
            return;
        };
        if preview {
            let Some(demo) = &mut self.demo else { return };
            let rules = Arc::make_mut(&mut demo.rules);
            if let Some(n) = cap {
                rules.insert(key, n);
            } else {
                rules.remove(&key);
            }
        } else if let Err(error) = limits::set_limit(key, cap) {
            draft.error = Some(error);
            return;
        }
        self.draft = None;
        // Saving a new limit moves its row into the saved group.
        let view = self.snapshot(preview);
        if let Some(i) = self.matches(&view).iter().position(|item| item.key == key) {
            self.page = i / PER_PAGE;
        }
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui, preview: bool) {
        let view = self.snapshot(preview);
        let editing = self.editing();
        ui.text(Small, 268., 110., SCOPE, MUTED);
        ui.text(Small, 268., 132., HELP, MUTED);
        let search = Rect(266., 155., 445., 40.);
        if !ui.blocked && ui.input.pressed {
            self.searching = ui.clicked(search);
        }
        if self.searching && !ui.blocked && (ui.input.backspace || !ui.input.text.is_empty()) {
            if ui.input.backspace {
                self.query.pop();
            }
            self.query
                .extend(ui.input.text.chars().take(40usize.saturating_sub(self.query.chars().count())));
            self.page = 0;
        }
        ui.outline(search, if self.searching || ui.hot(search) { ui.accent } else { RULE });
        if !self.query.is_empty() {
            let clear = Rect(669., 155., 42., 40.);
            ui.icon(Icon::Close, 690., 175., 18., if ui.hot(clear) { ui.accent } else { MUTED });
            if ui.clicked(clear) {
                self.query.clear();
                self.page = 0;
            }
        }
        if self.query.is_empty() {
            ui.text(Body, 280., 175., SEARCH, MUTED);
        } else {
            let clip = ui.clip;
            ui.clip = Rect(280., 155., 388., 40.);
            let x = (668. - ui.width(Body, &self.query)).min(280.);
            ui.text(Body, x, 175., &self.query, TEXT);
            ui.clip = clip;
        }
        if ui.button(Rect(723., 155., 197., 40.), "Saved limits only", self.saved_only) {
            self.saved_only = !self.saved_only;
            self.page = 0;
        }

        let items = self.matches(&view);
        let mut step = 0;
        if items.len() > PER_PAGE {
            if ui.button(Rect(815., 565., 47., 34.), "<", false) || (!ui.blocked && ui.input.wheel > 0.)
            {
                step = -1;
            }
            if ui.button(Rect(873., 565., 47., 34.), ">", false) || (!ui.blocked && ui.input.wheel < 0.)
            {
                step = 1;
            }
        }
        let range = self.range(items.len(), step);
        ui.text(Small, 270., 582., &range, MUTED);
        if items.is_empty() {
            let hint = if self.saved_only {
                "Turn off Saved limits only to browse all items."
            } else {
                "Try a different item name or ID."
            };
            ui.center(Body, Rect(266., 305., 654., 55.), hint, MUTED);
        }
        if view.counts.is_none() {
            ui.text(Small, 462., 582., "Bag counts unavailable", MUTED);
        }
        ui.text(Small, 277., 219., "ITEM", ui.accent);
        ui.center(Small, Rect(572., 205., 106., 28.), "IN BAG", ui.accent);
        ui.center(Small, Rect(678., 205., 117., 28.), "LIMIT", ui.accent);
        for (i, item) in items.iter().skip(self.page * PER_PAGE).take(PER_PAGE).enumerate() {
            let y = 237. + i as f32 * 45.;
            let row = Rect(266., y, 654., 45.);
            ui.fill(Rect(266., y, 654., 1.), RULE);
            if ui.hot(row) {
                ui.fill(row, HOVER);
            }
            let face = if ui.width(Body, item.name) > 291. { Small } else { Body };
            ui.text(face, 277., y + 22., item.name, TEXT);
            ui.center(Body, Rect(572., y, 106., 45.), &view.bag(item.key), TEXT);
            let saved = view.rules.contains_key(&item.key);
            ui.center(
                Body,
                Rect(678., y, 117., 45.),
                &view.cap(item.key),
                if saved { ui.accent } else { MUTED },
            );
            ui.button(Rect(806., y + 5., 112., 35.), if saved { "Edit" } else { "Set limit" }, false);
            if ui.clicked(row) {
                self.edit(item, &view);
            }
        }
        if editing {
            ui.blocked = false;
            self.popup(ui, &view, preview);
        }
    }

    fn popup(&mut self, ui: &mut Ui, view: &Snapshot, preview: bool) {
        let Some(draft) = &mut self.draft else { return };
        let panel = Rect(215., 145., 530., 370.);
        if ui.input.escape || (ui.input.pressed && !panel.contains(ui.input.pointer)) {
            self.draft = None;
            return;
        }
        let key = draft.item.key;
        ui.fill(Rect(0., 0., 960., 660.), [0, 0, 0, 155]);
        ui.fill(panel, [23, 31, 33, 255]);
        ui.outline(panel, ui.accent);
        ui.text(Body, 243., 185., draft.item.name, TEXT);
        let detail =
            format!("#{key}     ·     In bag  {}     ·     Limit  {}", view.bag(key), view.cap(key));
        ui.text(Small, 243., 216., &detail, MUTED);
        ui.fill(Rect(243., 238., 474., 1.), RULE);
        ui.text(Body, 243., 278., "Bag limit", TEXT);
        let field = Rect(399., 256., 318., 44.);
        if ui.clicked(field) {
            draft.select_all = true;
        }
        if ui.input.backspace || !ui.input.text.is_empty() {
            if draft.select_all {
                draft.text.clear();
                draft.select_all = false;
            }
            if ui.input.backspace {
                draft.text.pop();
            }
            draft.text.extend(ui.input.text.chars().take(16usize.saturating_sub(draft.text.len())));
            draft.error = None;
        }
        if draft.select_all {
            ui.fill(field, HOVER);
        }
        ui.outline(field, ui.accent);
        ui.center(Body, field, &draft.text, TEXT);
        ui.text(Small, 243., 327., HELP, MUTED);
        if let Some(message) = draft.message() {
            ui.wrapped(243., 361., 474., message, [255, 141, 119, 255]);
        } else {
            ui.text(Small, 243., 361., &draft.effect(view), ui.accent);
            if !preview {
                ui.text(Small, 243., 392., "Limits are saved in DesertTooling.limits.", MUTED);
            }
        }
        if ui.button(Rect(243., 442., 132., 43.), "Cancel", false) {
            self.draft = None;
        } else if view.rules.contains_key(&key)
            && ui.button(Rect(390., 442., 180., 43.), "Remove limit", false)
        {
            self.save(true, preview);
        } else if ui.button(Rect(585., 442., 132., 43.), "Apply", true) || ui.input.enter {
            self.save(false, preview);
        }
    }

    #[cfg(all(windows, feature = "legacy-imgui"))]
    pub(crate) fn draw_imgui(&mut self, ui: &imgui::Ui) {
        let view = self.snapshot(false);
        ui.text_wrapped(SCOPE);
        ui.text_wrapped(HELP);
        ui.set_next_item_width(ui.content_region_avail()[0] * 0.56);
        if ui.input_text("##Search", &mut self.query).hint(SEARCH).build() {
            self.page = 0;
        }
        ui.same_line();
        if ui.checkbox("Saved limits only", &mut self.saved_only) {
            self.page = 0;
        }
        let items = self.matches(&view);
        let mut step = 0;
        if items.len() > PER_PAGE {
            if ui.button("Previous") {
                step = -1;
            }
            ui.same_line();
            if ui.button("Next") {
                step = 1;
            }
            ui.same_line();
        }
        ui.text_disabled(self.range(items.len(), step));
        if view.counts.is_none() {
            ui.text_disabled("Bag counts unavailable");
        }
        let mut open = false;
        for item in items.iter().skip(self.page * PER_PAGE).take(PER_PAGE) {
            let _id = ui.push_id_usize(item.key as usize);
            ui.separator();
            ui.text_wrapped(item.name);
            if ui.button(if view.rules.contains_key(&item.key) { "Edit" } else { "Set limit" }) {
                self.edit(item, &view);
                open = true;
            }
            ui.same_line();
            ui.text(format!("In bag  {}      Limit  {}", view.bag(item.key), view.cap(item.key)));
        }
        if open {
            ui.open_popup("Bag limit");
        }
        let Some(_popup) = ui.modal_popup_config("Bag limit").always_auto_resize(true).begin_popup()
        else {
            return;
        };
        let Some(draft) = &mut self.draft else {
            ui.close_current_popup();
            return;
        };
        let key = draft.item.key;
        ui.text(format!("{}    #{key}", draft.item.name));
        ui.text(format!("In bag  {}      Limit  {}", view.bag(key), view.cap(key)));
        if draft.select_all {
            ui.set_keyboard_focus_here();
            draft.select_all = false;
        }
        let enter = ui
            .input_text("Bag limit", &mut draft.text)
            .chars_decimal(true)
            .auto_select_all(true)
            .enter_returns_true(true)
            .build();
        if ui.is_item_edited() {
            draft.error = None;
        }
        ui.text_disabled(HELP);
        if let Some(message) = draft.message() {
            ui.text_wrapped(message);
        } else {
            ui.text(draft.effect(&view));
            ui.text_disabled("Limits are saved in DesertTooling.limits.");
        }
        let cancel = ui.button("Cancel");
        ui.same_line();
        let remove = view.rules.contains_key(&key) && ui.button("Remove limit");
        ui.same_line();
        let apply = ui.button("Apply");
        if cancel || ui.is_key_pressed(imgui::Key::Escape) {
            self.draft = None;
        } else if remove || apply || enter {
            self.save(remove, false);
        }
        if self.draft.is_none() {
            ui.close_current_popup();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use desert_ui::{Atlas, Frame, Input};

    #[test]
    fn search_saved_filter_and_missing_bag() {
        let mut panel = Panel::default();
        let mut view = panel.snapshot(true);
        panel.query = "  cAMel Crick  ".into();
        assert_eq!(panel.matches(&view)[0].key, 1001198);
        panel.query = "757002".into();
        assert_eq!(panel.matches(&view)[0].name, "Marigold");
        panel.query.clear();
        panel.saved_only = true;
        assert_eq!(panel.matches(&view).len(), 2);
        assert_eq!(view.bag(757002), "99");
        assert_eq!(view.bag(1), "0");
        let marigold = panel.matches(&view).into_iter().find(|item| item.key == 757002).unwrap();
        panel.edit(marigold, &view);
        let draft = panel.draft.as_mut().unwrap();
        assert_eq!(draft.effect(&view), "Room for 1 more before auto gather stops.");
        draft.text = "50".into();
        assert_eq!(draft.effect(&view), "Auto gather will resume below 50.");
        view.counts = None;
        assert_eq!(view.bag(1), "—");
        assert_eq!(panel.range(15, 100), "15–15 of 15");
        assert_eq!(panel.range(0, 0), "No matching items");
        assert_eq!(panel.page, 0);
    }

    #[test]
    fn preview_edits_validate_apply_cancel_and_remove() {
        let mut panel = Panel::default();
        let atlas = Atlas::new().unwrap();
        let mut frame = Frame::default();
        let mut draw = |panel: &mut Panel, input| {
            let mut ui = Ui::begin(&atlas, &mut frame, [984., 684.], 1., input, TEXT);
            ui.blocked = panel.editing();
            panel.draw(&mut ui, true);
        };
        let click = |x, y| Input { pointer: [x, y], pressed: true, ..Input::default() };
        let enter = |s: &str| Input { text: s.into(), enter: true, ..Input::default() };
        let first = click(855., 257.);
        draw(&mut panel, click(376., 170.));
        draw(&mut panel, enter("Marigold"));
        draw(&mut panel, first.clone());
        assert!(panel.editing());
        draw(&mut panel, enter("1000000000"));
        assert!(panel.editing());
        assert_eq!(panel.snapshot(true).cap(757002), "100");
        draw(&mut panel, Input { escape: true, ..Input::default() });
        assert!(!panel.editing());
        draw(&mut panel, first.clone());
        draw(&mut panel, enter("0"));
        assert_eq!(panel.snapshot(true).cap(757002), "Skip");
        draw(&mut panel, first.clone());
        draw(&mut panel, click(470., 460.));
        assert_eq!(panel.snapshot(true).cap(757002), "Unlimited");
        draw(&mut panel, first);
        draw(&mut panel, enter("125"));
        assert_eq!(panel.snapshot(true).cap(757002), "125");
        assert_eq!(panel.snapshot(true).bag(757002), "99");
        assert_eq!(Panel::default().snapshot(true).cap(757002), "100");
    }
}
