//! The menu exchanges plain snapshots and one-shot requests with Harvest.
//! The render thread never waits on a scan or gets a game address.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_RADIUS: u8 = 8;
pub const MAX_RADIUS: u8 = 25;
pub const FRESH: Duration = Duration::from_millis(900);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Score {
    pub value: i32,
    pub min: i32,
    pub max: i32,
    /// The native getter returns 0 for a confirmed lookup miss. A failed
    /// read instead has no Score and cannot be edited.
    pub new: bool,
}

impl Score {
    pub fn allows(self, desired: i32) -> bool {
        self.value != desired && (self.min..=self.max).contains(&desired)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// Unique for the lifetime of this actor in this scene.
    pub id: u64,
    pub eid: u32,
    pub name: &'static str,
    pub distance: f32,
    pub score: Option<Score>,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub rows: Vec<Row>,
    pub editable: bool,
    pub message: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Edit {
    pub id: u64,
    pub expected: Score,
    pub desired: i32,
    pub radius: u8,
    pub at: Instant,
}

#[derive(Default)]
struct Board {
    viewed: Option<(Instant, u8)>,
    frame: Option<(Instant, Arc<View>)>,
    pending: Option<Edit>,
    busy: bool,
}

static BOARD: Mutex<Board> = Mutex::new(Board { viewed: None, frame: None, pending: None, busy: false });

impl Board {
    fn submit(&mut self, edit: Edit) -> bool {
        let Some((at, view)) = &self.frame else { return false };
        if self.busy
            || !view.editable
            || at.elapsed() >= FRESH
            || !edit.expected.allows(edit.desired)
            || !self.viewed.is_some_and(|(t, r)| t.elapsed() < FRESH && r == edit.radius)
            || !view.rows.iter().any(|row| {
                row.id == edit.id
                    && row.score == Some(edit.expected)
                    && row.distance <= f32::from(edit.radius)
            })
        {
            return false;
        }
        self.busy = true;
        if let Some((_, snapshot)) = &mut self.frame {
            let view = Arc::make_mut(snapshot);
            view.editable = false;
            view.message = "Checking this NPC...".into();
        }
        self.pending = Some(edit);
        true
    }
}

/// Refresh interest while the tab is open. The worker only scans on demand.
pub fn view(radius: u8) -> Option<Arc<View>> {
    let mut board = BOARD.try_lock().ok()?;
    board.viewed = Some((Instant::now(), radius.clamp(1, MAX_RADIUS)));
    let (at, snapshot) = board.frame.as_ref()?;
    (at.elapsed() < FRESH).then(|| Arc::clone(snapshot))
}

pub fn apply(id: u64, expected: Score, desired: i32, radius: u8) -> bool {
    BOARD.try_lock().is_ok_and(|mut b| b.submit(Edit { id, expected, desired, radius, at: Instant::now() }))
}

/// Worker only. A pending edit must be completed or rejected even after closing the menu.
pub fn poll() -> Option<(u8, Option<Edit>)> {
    let mut board = BOARD.try_lock().ok()?;
    let (at, radius) = board.viewed?;
    if !board.busy && at.elapsed() >= FRESH {
        board.frame = None;
        return None;
    }
    Some((radius, board.pending.take()))
}

pub fn publish(mut view: View, busy: bool) {
    if let Ok(mut board) = BOARD.lock() {
        board.busy = busy || board.pending.is_some();
        view.editable &= !board.busy;
        board.frame = Some((Instant::now(), Arc::new(view)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_a_fresh_in_range_unchanged_row_and_single_submission() {
        let expected = Score { value: 0, min: -100, max: 100, new: false };
        let row = Row { id: 5, eid: 7, name: "Smith", distance: 4., score: Some(expected) };
        let at = Instant::now();
        let mut b = Board {
            viewed: Some((at, 8)),
            frame: Some((at, Arc::new(View { rows: vec![row], editable: true, message: String::new() }))),
            ..Board::default()
        };
        let e = Edit { id: 5, expected, desired: -25, radius: 8, at };
        assert!(!b.submit(Edit { desired: 101, ..e }));
        assert!(!b.submit(Edit { expected: Score { new: true, ..expected }, ..e }));
        assert!(!b.submit(Edit { id: 6, ..e }));
        b.viewed = Some((at, 3));
        assert!(!b.submit(Edit { radius: 3, ..e }));
        b.viewed = Some((at, 8));
        assert!(b.submit(e));
        assert!(!b.submit(e));
        b.busy = false;
        let (t, snapshot) = b.frame.as_mut().unwrap();
        assert!(!snapshot.editable);
        Arc::make_mut(snapshot).editable = true;
        *t = at - FRESH;
        assert!(!b.submit(e));
    }
}
