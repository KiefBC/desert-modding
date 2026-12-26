//! Session-only Trust controls. Both frontends keep a single draft bound
//! to the actor and the score that the player actually saw.
use desert_core::trust::{self, Row, Score, View, DEFAULT_RADIUS, MAX_RADIUS};
use desert_ui::{
    Face::{Body, Small},
    Rect, Ui, HOVER, MUTED, RULE, TEXT,
};
use std::time::{Duration, Instant};

const PER_PAGE: usize = 4;
const RADIUS: u64 = 0;

#[derive(Clone, Copy)]
struct Draft {
    id: u64,
    expected: Score,
    desired: i32,
    position: usize,
}

pub(crate) struct Panel {
    radius: u8,
    page: usize,
    drag: Option<u64>,
    draft: Option<Draft>,
    notice: Option<(Instant, &'static str)>,
    demo: Option<View>,
}

impl Default for Panel {
    fn default() -> Self {
        Self { radius: DEFAULT_RADIUS, page: 0, drag: None, draft: None, notice: None, demo: None }
    }
}

impl Panel {
    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(crate) fn cancel(&mut self) {
        self.draft = None;
        self.drag = None;
        self.notice = None;
        self.page = 0;
    }

    fn set_radius(&mut self, radius: u8) {
        if radius != self.radius {
            self.radius = radius.clamp(1, MAX_RADIUS);
            self.page = 0;
            self.draft = None;
            self.notice = None;
        }
    }

    fn change_page(&mut self, step: isize, count: usize) {
        let last = count.saturating_sub(1) / PER_PAGE;
        let page = self.page.saturating_add_signed(step).min(last);
        if self.page != page {
            self.cancel();
            self.page = page;
        }
    }

    fn snapshot(&mut self, preview: bool) -> View {
        let view = if preview {
            self.demo.get_or_insert_with(demo).clone()
        } else if let Some(view) = trust::view(self.radius) {
            (*view).clone()
        } else {
            return View { message: "Looking for nearby NPCs...".into(), ..View::default() };
        };
        self.reconcile(view)
    }

    fn reconcile(&mut self, mut view: View) -> View {
        let filtered = view.rows.len();
        view.rows.retain(|r| r.distance <= f32::from(self.radius));
        self.change_page(0, view.rows.len());
        if let Some(draft) = self.draft {
            let index = view.rows.iter().position(|r| r.id == draft.id && r.score == Some(draft.expected));
            if let Some(index) = index.filter(|_| view.editable && draft.position < view.rows.len()) {
                // Keep Apply under the same pointer even when two actors cross.
                view.rows.swap(index, draft.position);
            } else {
                self.draft = None;
                self.drag = None;
                self.notice = Some((Instant::now(), "NPC or Trust changed. Draft cleared."));
            }
        }
        if let Some((_, message)) = self.notice.filter(|(t, _)| t.elapsed() < Duration::from_secs(3)) {
            view.message = message.into();
        } else if view.editable && view.rows.is_empty() && filtered > 0 {
            view.message = "No eligible NPCs in range.".into();
        }
        view
    }

    fn proposed(&self, id: u64, score: Score) -> i32 {
        self.draft.filter(|d| d.id == id).map_or(score.value, |d| d.desired)
    }

    fn stage(&mut self, position: usize, row: Row, score: Score, desired: i32) {
        let desired = desired.clamp(score.min, score.max);
        self.draft =
            score.allows(desired).then_some(Draft { id: row.id, expected: score, desired, position });
        self.notice = None;
    }

    fn apply(&mut self, row: Row, preview: bool) {
        let Some(d) = self.draft.filter(|d| {
            d.id == row.id
                && row.score == Some(d.expected)
                && d.expected.allows(d.desired)
                && row.distance <= f32::from(self.radius)
        }) else {
            return;
        };
        if preview {
            if let Some(r) = self.demo.as_mut().and_then(|v| v.rows.iter_mut().find(|r| r.id == d.id)) {
                r.score = Some(Score { value: d.desired, new: false, ..d.expected });
            }
        } else if !trust::apply(d.id, d.expected, d.desired, self.radius) {
            self.notice = Some((Instant::now(), "Request skipped. Check the current Trust and try again."));
            return;
        }
        self.draft = None;
        self.notice = None;
    }

    fn range(&self, count: usize) -> String {
        if count <= PER_PAGE {
            return format!("{count} nearby");
        }
        let start = self.page * PER_PAGE;
        format!("{}-{} of {}", start + 1, (start + PER_PAGE).min(count), count)
    }

    fn slider(&mut self, ui: &mut Ui, rect: Rect, id: u64, value: i32, min: i32, max: i32) -> Option<i32> {
        if ui.clicked(rect) {
            self.drag = Some(id);
        }
        let span = (max - min) as f32;
        ui.slider(rect, (value - min) as f32 / span, self.drag == Some(id))
            .map(|t| min + (t * span).round() as i32)
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui, preview: bool) {
        if !ui.input.down {
            self.drag = None;
        }
        ui.text(Body, 271., 119., "Radius", TEXT);
        if let Some(r) =
            self.slider(ui, Rect(351., 102., 208., 34.), RADIUS, self.radius.into(), 1, MAX_RADIUS.into())
        {
            self.set_radius(r as u8);
        }
        ui.text(Body, 582., 119., &format!("{} m", self.radius), ui.accent);
        let view = self.snapshot(preview);
        let count = view.rows.len();
        if count > PER_PAGE {
            let prev = ui.button(Rect(813., 102., 45., 34.), "<", false);
            let next = ui.button(Rect(870., 102., 45., 34.), ">", false);
            if self.drag.is_none() {
                if prev || ui.input.wheel > 0. {
                    self.change_page(-1, count);
                }
                if next || ui.input.wheel < 0. {
                    self.change_page(1, count);
                }
            }
        }
        let range = self.range(count);
        let right = if count > PER_PAGE { 793. } else { 915. };
        ui.text(Body, right - ui.width(Body, &range), 119., &range, MUTED);
        let clip = ui.clip;
        ui.clip = Rect(266., 100., 654., 504.);
        ui.text(Small, 271., 155., &view.message, MUTED);
        for (i, &row) in view.rows.iter().enumerate().skip(self.page * PER_PAGE).take(PER_PAGE) {
            let y = 177. + (i % PER_PAGE) as f32 * 106.;
            ui.fill(Rect(266., y, 654., 1.), RULE);
            if self.draft.is_some_and(|d| d.id == row.id && d.desired != d.expected.value) {
                ui.fill(Rect(266., y + 1., 654., 105.), HOVER);
            }
            let mut name = row.name.to_owned();
            if ui.width(Body, &name) > 308. {
                while !name.is_empty() && ui.width(Body, &name) > 286. {
                    name.pop();
                }
                name.push('…');
            }
            ui.text(Body, 278., y + 26., &name, TEXT);
            let detail = format!("{:.1} m   ·   #{:08X}", row.distance, row.eid);
            ui.text(Small, 595., y + 26., &detail, MUTED);
            let Some(score) = row.score else {
                ui.text(Small, 278., y + 68., "Trust unavailable", MUTED);
                continue;
            };
            let current = current(score);
            ui.text(Body, 909. - ui.width(Body, &current), y + 26., &current, ui.accent);
            let mut value = self.proposed(row.id, score);
            if view.editable {
                ui.center(Small, Rect(266., y + 72., 40., 24.), &score.min.to_string(), MUTED);
                ui.center(Small, Rect(566., y + 72., 40., 24.), &score.max.to_string(), MUTED);
                if let Some(new) =
                    self.slider(ui, Rect(286., y + 42., 300., 36.), row.id, value, score.min, score.max)
                {
                    value = new;
                    self.stage(i, row, score, value);
                }
            } else {
                ui.text(Small, 278., y + 69., "Read only", MUTED);
                continue;
            }
            ui.center(Body, Rect(601., y + 42., 70., 36.), &value.to_string(), TEXT);
            let reset = Rect(691., y + 42., 96., 36.);
            let apply = Rect(799., y + 42., 110., 36.);
            if score.allows(value) {
                if ui.button(reset, "Reset", false) {
                    self.draft = None;
                }
                if ui.button(apply, "Apply", true) {
                    self.apply(row, preview);
                }
            } else {
                for (rect, label) in [(reset, "Reset"), (apply, "Apply")] {
                    ui.outline(rect, RULE);
                    ui.center(Body, rect, label, MUTED);
                }
            }
        }
        ui.clip = clip;
    }

    #[cfg(all(windows, feature = "legacy-imgui"))]
    pub(crate) fn draw_imgui(&mut self, ui: &imgui::Ui) {
        let mut radius = i32::from(self.radius);
        ui.set_next_item_width(ui.content_region_avail()[0] * 0.55);
        if ui.slider_config("Radius", 1, i32::from(MAX_RADIUS)).display_format("%d m").build(&mut radius) {
            self.set_radius(radius.clamp(1, MAX_RADIUS.into()) as u8);
        }
        let view = self.snapshot(false);
        let count = view.rows.len();
        ui.same_line();
        ui.text_disabled(self.range(count));
        ui.text_wrapped(&view.message);
        if count > PER_PAGE {
            if ui.button("Previous") {
                self.change_page(-1, count);
            }
            ui.same_line();
            if ui.button("Next") {
                self.change_page(1, count);
            }
        }
        for (i, &row) in view.rows.iter().enumerate().skip(self.page * PER_PAGE).take(PER_PAGE) {
            let _id = ui.push_id_usize(row.id as usize);
            ui.separator();
            ui.text_wrapped(format!("{}    {:.1} m    #{:08X}", row.name, row.distance, row.eid));
            let Some(score) = row.score else {
                ui.text_disabled("Trust unavailable");
                continue;
            };
            ui.text(format!("{}    ({} to {})", current(score), score.min, score.max));
            let mut value = self.proposed(row.id, score);
            let _ro = ui.begin_disabled(!view.editable);
            ui.set_next_item_width(ui.content_region_avail()[0] * 0.52);
            if ui.slider("##Trust", score.min, score.max, &mut value) {
                self.stage(i, row, score, value);
            }
            let _disabled = ui.begin_disabled(!score.allows(value));
            ui.same_line();
            if ui.button("Reset") {
                self.draft = None;
            }
            ui.same_line();
            if ui.button("Apply") {
                self.apply(row, false);
            }
        }
    }
}

fn current(score: Score) -> String {
    if score.new {
        "Trust 0 (new)".into()
    } else {
        format!("Trust {}", score.value)
    }
}

/// Only the offline preview passes preview=true. Changes stay in this panel.
fn demo() -> View {
    let rows = [
        ("Delkin", 1.4, 48, -100, false),
        ("Hernandian Guard", 3.2, -12, -100, false),
        ("Brown Dog", 5.1, 78, 0, false),
        ("Hernandian Guard", 6.8, 0, -100, true),
        ("Bear", 9.0, 28, -100, false),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, distance, value, min, new))| Row {
        name,
        distance,
        id: i as u64 + 1,
        eid: 0xb0100384 + i as u32,
        score: Some(Score { value, min, max: 100, new }),
    })
    .collect();
    View { rows, editable: true, message: "Sample NPCs   ·   Choose a Trust value, then Apply.".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_follows_actor_and_expires_on_change() {
        let mut panel = Panel::default();
        let mut v = panel.snapshot(true);
        assert_eq!(v.rows.len(), 4);
        let guard = v.rows[1];
        let score = guard.score.unwrap();
        panel.stage(1, guard, score, -55);
        v.rows.swap(1, 3);
        let mut next = panel.reconcile(v);
        assert_eq!(next.rows[1].id, guard.id);
        assert_eq!(panel.proposed(guard.id, score), -55);
        panel.apply(next.rows[3], true);
        assert_eq!(panel.snapshot(true).rows[3].score.unwrap().value, 0);
        next.rows[1].score.as_mut().unwrap().value += 1;
        panel.reconcile(next);
        assert!(panel.draft.is_none());
        panel.stage(1, guard, score, -55);
        panel.set_radius(2);
        assert!(panel.draft.is_none());
        assert_eq!(panel.snapshot(true).rows.len(), 1);
    }

    #[test]
    fn preview_apply_is_explicit_and_local() {
        let mut panel = Panel::default();
        let row = panel.snapshot(true).rows[0];
        let score = row.score.unwrap();
        panel.stage(0, row, score, -17);
        assert_eq!(panel.snapshot(true).rows[0].score.unwrap(), score);
        panel.apply(row, true);
        assert_eq!(panel.snapshot(true).rows[0].score.unwrap().value, -17);
        assert_eq!(Panel::default().snapshot(true).rows[0].score.unwrap(), score);
        panel.set_radius(10);
        let all = panel.snapshot(true);
        assert_eq!(all.rows.len(), 5);
        panel.change_page(1, 5);
        assert_eq!(panel.range(5), "5-5 of 5");
        panel.change_page(-1, 5);
        assert_eq!(panel.range(5), "1-4 of 5");
    }
}
