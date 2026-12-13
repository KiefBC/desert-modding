//! Per-entity pickup lifecycle. The client actor token is only compared for
//! equality. The caller provides time and lazy observations, and handles logs.

#![forbid(unsafe_code)]

use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Give other targets a chance when the same entity repeatedly stays put.
pub const MAX_ATTEMPTS: u8 = 3;
pub const RETRY_PAUSE: Duration = Duration::from_secs(30);

/// The channel belongs to one actor in one world. Dropping its receiver on a
/// world change also discards any late acknowledgement from the old sweep.
#[derive(Debug, PartialEq, Eq)]
pub enum Ack {
    Sent(Instant),
    Owned,
    OwnershipUnknown(Instant),
}

enum Status {
    Queued(mpsc::Receiver<Ack>),
    Pending(Instant),
    Owned,
    Granted,
    Retry,
    Paused(Instant),
}

pub struct Pickup {
    pub actor: usize,
    pub name: String,
    attempts: u8,
    catch_row: Option<u16>,
    status: Status,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Review {
    Keep,
    Forget,
    Granted,
    Gone(Duration),
    Retry(Duration),
    Paused,
}

impl Pickup {
    pub fn new(actor: usize, name: &str, catch_row: Option<u16>) -> Self {
        Self { actor, name: name.to_owned(), catch_row, attempts: 0, status: Status::Retry }
    }

    pub fn queued(&mut self, ack: mpsc::Receiver<Ack>) {
        self.status = Status::Queued(ack);
    }

    pub fn attempts(&self) -> u8 { self.attempts }

    pub fn blocks_pickup(&self) -> bool {
        !matches!(self.status, Status::Retry)
    }

    #[cfg(test)]
    pub fn granted(&self) -> bool {
        matches!(self.status, Status::Granted)
    }

    pub fn needs_review(&self) -> bool {
        matches!(self.status, Status::Queued(_) | Status::Pending(_))
    }

    pub fn on_cooldown(&self) -> bool {
        self.needs_review() || matches!(self.status, Status::Paused(_))
    }

    /// Poll the acknowledgement before charging an attempt. A missing actor
    /// can still have a matching grant. A reused ID cannot inherit one.
    pub fn review(
        &mut self,
        now: Instant,
        cooldown: Duration,
        current: Option<usize>,
        granted: impl FnOnce(u16, Instant) -> bool,
        candidate: impl FnOnce(usize) -> bool,
    ) -> Review {
        let present = current == Some(self.actor);
        let keep_if = |keep| if keep { Review::Keep } else { Review::Forget };
        let sent = match &self.status {
            Status::Queued(ack) => match ack.try_recv() {
                Ok(Ack::Owned) => {
                    self.status = Status::Owned;
                    return keep_if(present);
                }
                Ok(Ack::OwnershipUnknown(at)) => {
                    self.status = Status::Paused(at);
                    return keep_if(present && now.saturating_duration_since(at) < RETRY_PAUSE);
                }
                Ok(Ack::Sent(sent)) => {
                    self.attempts = self.attempts.saturating_add(1);
                    self.status = Status::Pending(sent);
                    sent
                }
                Err(mpsc::TryRecvError::Empty) => return Review::Keep,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status = Status::Retry;
                    return keep_if(present && self.attempts > 0);
                }
            },
            Status::Owned | Status::Granted | Status::Retry => return keep_if(present),
            Status::Paused(start) => return keep_if(present && now.saturating_duration_since(*start) < RETRY_PAUSE),
            Status::Pending(sent) => *sent,
        };
        if current.is_some() && !present {
            return Review::Forget;
        }
        if self.catch_row.is_some_and(|row| granted(row, sent)) {
            self.status = Status::Granted;
            return Review::Granted;
        }
        let age = now.saturating_duration_since(sent);
        if !present || !candidate(self.actor) {
            return Review::Gone(age);
        }
        if age < cooldown {
            return Review::Keep;
        }
        if self.attempts >= MAX_ATTEMPTS {
            self.status = Status::Paused(now);
            Review::Paused
        } else {
            self.status = Status::Retry;
            Review::Retry(age)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(at: Instant) -> mpsc::Receiver<Ack> {
        let (tx, rx) = mpsc::sync_channel(1);
        tx.try_send(Ack::Sent(at)).unwrap();
        rx
    }

    #[test]
    fn ownership_refusals_are_scoped_to_the_actor_and_never_consume_attempts() {
        let now = Instant::now();
        for result in [Ack::Owned, Ack::OwnershipUnknown(now)] {
            let confirmed = result == Ack::Owned;
            let (tx, rx) = mpsc::sync_channel(1);
            let mut p = Pickup::new(11, "drop", None);
            p.queued(rx);
            tx.try_send(result).unwrap();
            let review = |p: &mut Pickup, elapsed, actor| {
                p.review(now + elapsed, Duration::ZERO, actor, |_, _| panic!(), |_| panic!())
            };
            assert_eq!(review(&mut p, Duration::ZERO, Some(11)), Review::Keep);
            assert_eq!(p.attempts(), 0);
            assert!(p.blocks_pickup());
            assert_eq!(review(&mut p, Duration::from_millis(29_999), Some(11)), Review::Keep);
            assert_eq!(review(&mut p, RETRY_PAUSE, Some(11)), if confirmed { Review::Keep } else { Review::Forget });
            assert_eq!(review(&mut p, RETRY_PAUSE, Some(12)), Review::Forget);
            assert_eq!(review(&mut p, RETRY_PAUSE, None), Review::Forget);
        }
    }

    #[test]
    fn cancelled_retries_preserve_only_acknowledged_attempts() {
        let mut p = Pickup::new(11, "drop", None);
        let mut now = Instant::now();
        let cooldown = Duration::from_secs(1);
        for attempt in 1..=3 {
            assert!(!p.blocks_pickup());
            p.queued(sent(now));
            now += cooldown;
            let result = p.review(now, cooldown, Some(11), |_, _| panic!(), |_| true);
            assert_eq!(p.attempts(), attempt);
            if attempt == 3 {
                assert_eq!(result, Review::Paused);
                break;
            }
            assert_eq!(result, Review::Retry(cooldown));
            let (tx, rx) = mpsc::sync_channel(1);
            p.queued(rx);
            assert!(p.needs_review());
            drop(tx);
            assert_eq!(p.review(now, cooldown, Some(11), |_, _| panic!(), |_| panic!()), Review::Keep);
            assert_eq!(p.attempts(), attempt);
        }
        assert!(p.on_cooldown());
        assert!(!p.needs_review());
        for (ms, expected) in [(29_999, Review::Keep), (30_000, Review::Forget)] {
            let at = now + Duration::from_millis(ms);
            assert_eq!(p.review(at, cooldown, Some(11), |_, _| panic!(), |_| panic!()), expected);
        }
    }

    #[test]
    fn a_grant_can_outlive_the_actor_but_cannot_transfer_to_a_reused_id() {
        let now = Instant::now();
        for (current, expected) in [(None, Review::Granted), (Some(12), Review::Forget)] {
            let mut p = Pickup::new(11, "hedgehog", Some(3850));
            p.queued(sent(now));
            let result = p.review(now, Duration::ZERO, current, |row, at| {
                assert!(current.is_none());
                row == 3850 && at == now
            }, |_| panic!());
            assert_eq!(result, expected);
            assert_eq!(p.granted(), current.is_none());
        }
    }
}
