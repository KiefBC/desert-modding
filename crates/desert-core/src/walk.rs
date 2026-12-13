//! A bounds-checked cursor over one static-info record's raw bytes, and the
//! sub-readers the `factionnode` and `dropsetinfo` walks share: the inline
//! condition trees and the drop entry.
//!
//! **A port, with a twin.** `crates/tools/src/gimmick_walk.rs` (`R`,
//! `cond_node`, `opt_cond`, `drop_entry`, `opt_drop`, `LEAVES`, the `Key`
//! leaf) is the offline original, which `gen-dropsets` and `gen-containers`
//! walk every record of the game's archive tables with; `crates/tools/` and
//! `desert-core` do not depend on each other, deliberately (the same
//! arrangement as `crates/tools/src/records.rs`, which mirrors
//! `gimmick::HeaderShape`). The two must read the same bytes the same way:
//! `crates/desert-core/tests/dispatch_walk_real.rs` walks every `factionnode`
//! and `dropsetinfo` record of the extracted tables through this copy, and a
//! width that differs from the twin's surfaces there as a walk that does not
//! end on its record's last byte.
//!
//! What differs from the twin, on purpose, because this copy runs inside the
//! game on a game thread (the dispatch loader hooks):
//!
//! - a failure is a [`Stop`], a `&'static str` and an offset, never a
//!   formatted `String`: a walk that fails allocates nothing;
//! - every list count is held to [`MAX_COUNT`] **and** to the bytes left in
//!   the record (every element of every list walked here is at least one byte
//!   long, so a count larger than what is left could never be read anyway),
//!   which bounds the work a corrupt count can cause by the record's length;
//! - nothing here indexes, unwraps or panics; every read is `get` plus
//!   `checked_add`.
//!
//! Pure and always compiled, so everything is unit tested natively.

/// Why a walk stopped: what it was reading, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stop {
    pub what: &'static str,
    pub at: usize,
}

/// A walk's result.
pub type Walked<T> = Result<T, Stop>;

/// The largest list count any walk accepts, as in the twin. Real counts are
/// far smaller (the longest `dropsetinfo` row has a few hundred entries).
pub const MAX_COUNT: usize = 100_000;

/// The deepest condition tree [`cond_node`] follows, as in the twin. A deeper
/// one fails the record rather than recursing further on a game thread.
pub const MAX_DEPTH: usize = 64;

/// Cursor over one record's bytes. Every method reads what the named game
/// reader reads, and fails with a [`Stop`] instead of reading past the end.
pub struct Cursor<'a> {
    d: &'a [u8],
    o: usize,
}

impl<'a> Cursor<'a> {
    /// A cursor at offset `o` of `d`.
    pub fn new(d: &'a [u8], o: usize) -> Self {
        Self { d, o }
    }

    /// Where the next read starts.
    pub fn at(&self) -> usize {
        self.o
    }

    /// Bytes left after the cursor.
    pub fn left(&self) -> usize {
        self.d.len().saturating_sub(self.o)
    }

    /// Whether every byte of the record has been read: the exact-end check.
    pub fn at_end(&self) -> bool {
        self.o == self.d.len()
    }

    fn stop(&self, what: &'static str) -> Stop {
        Stop { what, at: self.o }
    }

    /// The next `n` bytes, or a stop that names `what`.
    pub fn take(&mut self, n: usize, what: &'static str) -> Walked<&'a [u8]> {
        let end = self.o.checked_add(n).ok_or(self.stop(what))?;
        let b = self.d.get(self.o..end).ok_or(self.stop(what))?;
        self.o = end;
        Ok(b)
    }

    pub fn skip(&mut self, n: usize) -> Walked<()> {
        self.take(n, "skip past the record end").map(|_| ())
    }

    pub fn u8(&mut self) -> Walked<u8> {
        self.take(1, "u8 past the record end")?.first().copied().ok_or(self.stop("u8"))
    }

    pub fn u16(&mut self) -> Walked<u16> {
        let b = self.take(2, "u16 past the record end")?;
        b.try_into().map(u16::from_le_bytes).map_err(|_| self.stop("u16"))
    }

    pub fn u32(&mut self) -> Walked<u32> {
        let b = self.take(4, "u32 past the record end")?;
        b.try_into().map(u32::from_le_bytes).map_err(|_| self.stop("u32"))
    }

    pub fn u64(&mut self) -> Walked<u64> {
        let b = self.take(8, "u64 past the record end")?;
        b.try_into().map(u64::from_le_bytes).map_err(|_| self.stop("u64"))
    }

    pub fn i64(&mut self) -> Walked<i64> {
        let b = self.take(8, "i64 past the record end")?;
        b.try_into().map(i64::from_le_bytes).map_err(|_| self.stop("i64"))
    }

    /// A list count: at most [`MAX_COUNT`], and at most the bytes left (no
    /// list walked here has an element shorter than one byte).
    pub fn n(&mut self) -> Walked<usize> {
        let at = self.o;
        let v = self.u32()? as usize;
        if v > MAX_COUNT || v > self.left() {
            return Err(Stop { what: "implausible list count", at });
        }
        Ok(v)
    }

    /// `u32 n` x element, each read by `f`.
    pub fn each(&mut self, mut f: impl FnMut(&mut Self) -> Walked<()>) -> Walked<()> {
        for _ in 0..self.n()? {
            f(self)?;
        }
        Ok(())
    }

    /// `u8 present` + `u32 n` x element (the twin's `oeach`).
    pub fn oeach(&mut self, f: impl FnMut(&mut Self) -> Walked<()>) -> Walked<()> {
        if self.opt()? {
            self.each(f)?;
        }
        Ok(())
    }

    /// `u32 n` x `u32`, skipped: a key list nothing here reads.
    pub fn skip_keys(&mut self) -> Walked<()> {
        let n = self.n()?;
        self.skip(n.checked_mul(4).ok_or(self.stop("key list too long"))?)
    }

    /// `u32 n` x `width` bytes, skipped.
    pub fn skip_list(&mut self, width: usize) -> Walked<()> {
        let n = self.n()?;
        self.skip(n.checked_mul(width).ok_or(self.stop("list too long"))?)
    }

    /// A plain string: `u32` length, bytes.
    pub fn s(&mut self) -> Walked<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n, "string past the record end")
    }

    /// A localised string: `u8 kind`, `u64 (recordKey << 32 | column)`, then a
    /// string. Returns the table key.
    pub fn ls(&mut self) -> Walked<u64> {
        self.skip(1)?;
        let k = self.u64()?;
        self.s()?;
        Ok(k)
    }

    /// The `u8` present byte an optional-field reader puts first. Strict: only
    /// 0 or 1.
    pub fn opt(&mut self) -> Walked<bool> {
        let at = self.o;
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Stop { what: "present byte neither 0 nor 1", at }),
        }
    }
}

/// What one condition leaf's `+0x80` reader takes: `pre` bytes, then (when
/// `string`) a `u32`-length string, then `post` bytes; and whether its
/// `+0x98` reader is the shared one (`u8 present` + string, 8 bytes, three
/// `u8`) rather than nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct L {
    pre: usize,
    string: bool,
    post: usize,
    s98: bool,
}

/// Condition leaf subtype -> its reader, in the numbering [`cond_subtype`]
/// maps the on-disk subtype into: a copy of the twin's `LEAVES`, which says
/// how each width was measured (and names each subtype in its comment).
/// A width that is wrong surfaces as a walk that does not end on its record's
/// last byte.
const LEAVES: &[(u16, L)] = &[
    (0x001, L { pre: 9, string: false, post: 0, s98: true }), // GetHpPercent, 2
    (0x002, L { pre: 0, string: false, post: 0, s98: false }), // CheckNone
    (0x004, L { pre: 6, string: false, post: 0, s98: true }), // IsHiredMercenary, 55
    (0x007, L { pre: 8, string: false, post: 0, s98: true }), // CheckTime, 12
    (0x008, L { pre: 0, string: false, post: 0, s98: true }), // IsNightTime
    (0x009, L { pre: 5, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x00B, L { pre: 6, string: false, post: 0, s98: true }), // CheckEquipItem, 28
    (0x00C, L { pre: 4, string: false, post: 0, s98: true }), // CheckCharacterKey
    (0x00D, L { pre: 4, string: false, post: 0, s98: true }), // CheckFocusActorMountedVehicleType, 2
    (0x00E, L { pre: 5, string: false, post: 0, s98: true }), // CheckTribe, 62
    (0x010, L { pre: 1, string: false, post: 0, s98: true }), // CheckDead, 9
    (0x016, L { pre: 13, string: false, post: 0, s98: true }), // GetDataDefinedStaticStat, 1
    (0x017, L { pre: 13, string: false, post: 0, s98: true }), // GetDataDefinedRegenerateStat, 17
    (0x01B, L { pre: 0, string: false, post: 0, s98: true }), // IsFocusActor
    (0x01E, L { pre: 8, string: false, post: 0, s98: true }), // (unnamed), 6
    (0x01F, L { pre: 17, string: false, post: 0, s98: true }), // CheckActionAttribute
    (0x021, L { pre: 1, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x024, L { pre: 9, string: false, post: 0, s98: true }), // CheckKnowledge
    (0x025, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 5
    (0x027, L { pre: 16, string: false, post: 0, s98: true }), // CheckHaveItem
    (0x02C, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 3
    (0x02F, L { pre: 0, string: false, post: 0, s98: true }), // CheckBattle
    (0x030, L { pre: 0, string: false, post: 0, s98: true }), // CheckCCTime, 6
    (0x032, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x034, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 5
    (0x035, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 5
    (0x036, L { pre: 8, string: false, post: 0, s98: true }), // CheckCurrentEquipType, 8
    (0x037, L { pre: 12, string: false, post: 0, s98: true }), // CheckEquipType
    (0x046, L { pre: 4, string: false, post: 0, s98: true }), // CompleteQuest, 490
    (0x047, L { pre: 13, string: false, post: 0, s98: true }), // CompleteQuestTime, 24
    (0x048, L { pre: 4, string: false, post: 0, s98: true }), // CompleteMission
    (0x049, L { pre: 13, string: false, post: 0, s98: true }), // CompleteMissionTime, 84
    (0x04A, L { pre: 8, string: false, post: 0, s98: true }), // CompleteSubMission, 617
    (0x04B, L { pre: 6, string: false, post: 0, s98: true }), // CompleteStage, 71
    (0x04C, L { pre: 8, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x04D, L { pre: 4, string: false, post: 0, s98: true }), // PlayingQuest, 225
    (0x04E, L { pre: 4, string: false, post: 0, s98: true }), // PlayingMission, 177
    (0x050, L { pre: 4, string: false, post: 0, s98: false }), // StartQuest, 151
    (0x051, L { pre: 4, string: false, post: 0, s98: false }), // (unnamed), 4
    (0x052, L { pre: 13, string: false, post: 0, s98: false }), // QuestGaugePercent, 237
    (0x053, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 3
    (0x056, L { pre: 5, string: false, post: 0, s98: true }), // CheckDistanceHorizontalToTarget, 2
    (0x057, L { pre: 5, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x05B, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 4
    (0x05C, L { pre: 2, string: false, post: 0, s98: true }), // WantedLevel, 29
    (0x05D, L { pre: 9, string: false, post: 0, s98: true }), // CheckWantedPrice, 1
    (0x05E, L { pre: 1, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x05F, L { pre: 1, string: false, post: 0, s98: true }), // WantedState, 19
    (0x061, L { pre: 0, string: false, post: 0, s98: true }), // CheckWantedNPC, 1
    (0x066, L { pre: 4, string: false, post: 0, s98: true }), // CheckGimmickState
    (0x067, L { pre: 8, string: false, post: 0, s98: true }), // DockingGimmickState, 3
    (0x06F, L { pre: 16, string: false, post: 0, s98: false }), // (unnamed), 6
    (0x073, L { pre: 0, string: true, post: 0, s98: true }), // CheckGimmickTag, 115
    (0x075, L { pre: 0, string: true, post: 0, s98: true }), // CheckCatcheeGimmickTag
    (0x076, L { pre: 1, string: false, post: 0, s98: true }), // CheckCatcheeItemType, 2
    (0x07C, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x082, L { pre: 4, string: false, post: 0, s98: false }), // SpecialModeKey
    (0x086, L { pre: 0, string: false, post: 0, s98: true }), // IsInTown, 17
    (0x087, L { pre: 5, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x089, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 3
    (0x08A, L { pre: 4, string: false, post: 0, s98: true }), // IsInGamePlayTrigger, 2
    (0x08F, L { pre: 1, string: false, post: 0, s98: true }), // CheckTargetToPushInventory
    (0x090, L { pre: 6, string: false, post: 0, s98: true }), // CheckInventorySlotFreeCount, 3
    (0x099, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x09A, L { pre: 4, string: false, post: 0, s98: true }), // CheckField, 2
    (0x09B, L { pre: 1, string: false, post: 0, s98: true }), // IsTarget, 2
    (0x09E, L { pre: 7, string: false, post: 0, s98: true }), // CheckFriendlyLevel
    (0x0A2, L { pre: 1, string: false, post: 0, s98: true }), // (unnamed), 10
    (0x0A7, L { pre: 6, string: false, post: 0, s98: true }), // (unnamed), 5
    (0x0AC, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x0B0, L { pre: 5, string: false, post: 0, s98: true }), // CheckAttachedGimmickCount
    (0x0B8, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x0BC, L { pre: 9, string: false, post: 0, s98: true }), // GetGimmickVariable
    (0x0BE, L { pre: 1, string: false, post: 0, s98: true }), // (unnamed), 6
    (0x0C0, L { pre: 1, string: false, post: 0, s98: true }), // CheckNpcFunctionType, 2
    (0x0D0, L { pre: 6, string: false, post: 0, s98: false }), // CheckHaveMercenary, 24
    (0x0D3, L { pre: 5, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x0D4, L { pre: 5, string: false, post: 0, s98: true }), // CheckElementalMaterialStateFail
    (0x0D9, L { pre: 1, string: false, post: 0, s98: true }), // IsDockingChild
    (0x0DC, L { pre: 1, string: false, post: 0, s98: true }), // Weather, 7
    (0x0E0, L { pre: 1, string: false, post: 0, s98: true }), // IsFullGimmickAttachment
    (0x0E4, L { pre: 6, string: false, post: 0, s98: true }), // CheckExistStealItem, 4
    (0x0ED, L { pre: 4, string: false, post: 0, s98: true }), // CheckSpawnReason
    (0x104, L { pre: 0, string: false, post: 0, s98: true }), // IsCrimeTarget
    (0x107, L { pre: 4, string: false, post: 0, s98: true }), // CheckBuffTag
    (0x108, L { pre: 5, string: false, post: 0, s98: true }), // CheckRidingVehicleType, 18
    (0x10B, L { pre: 1, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x10E, L { pre: 4, string: false, post: 0, s98: false }), // Macro
    (0x114, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 4
    (0x115, L { pre: 1, string: false, post: 0, s98: true }), // CharacterTier, 8
    (0x117, L { pre: 6, string: false, post: 0, s98: true }), // GetFactionNodeState, 189
    (0x11A, L { pre: 6, string: false, post: 0, s98: true }), // (unnamed), 203
    (0x11C, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x11D, L { pre: 2, string: false, post: 0, s98: true }), // CheckCharacterGroupKey, 21
    (0x11F, L { pre: 9, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x126, L { pre: 4, string: false, post: 0, s98: true }), // CheckFactionKey, 3
    (0x12C, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x12D, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 4
    (0x12F, L { pre: 2, string: false, post: 0, s98: true }), // (unnamed), 3
    (0x130, L { pre: 25, string: false, post: 0, s98: true }), // CheckReserveSlot, 4
    (0x138, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x13A, L { pre: 4, string: false, post: 0, s98: false }), // CheckAttackName, 16
    (0x13D, L { pre: 2, string: false, post: 0, s98: true }), // CheckSpawnPositionRegion, 91
    (0x140, L { pre: 0, string: true, post: 3, s98: true }), // CheckCompleteLevelGimmick, 28
    (0x142, L { pre: 10, string: false, post: 0, s98: true }), // CheckShareValue, 2
    (0x149, L { pre: 9, string: false, post: 0, s98: true }), // GetCurrentSubLevel, 6
    (0x14C, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 3
    (0x14D, L { pre: 10, string: false, post: 0, s98: true }), // DockingChildTagCount
    (0x14E, L { pre: 0, string: false, post: 0, s98: true }), // HasBagDocking
    (0x150, L { pre: 1, string: false, post: 0, s98: true }), // IsInteractable, 5
    (0x151, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 6
    (0x155, L { pre: 4, string: false, post: 0, s98: true }), // LostActor, 64
    (0x159, L { pre: 1, string: false, post: 0, s98: true }), // CheckFlip
    (0x15F, L { pre: 4, string: false, post: 0, s98: true }), // IsGimmickPlacedByHousing
    (0x161, L { pre: 13, string: false, post: 0, s98: true }), // (unnamed), 12
    (0x163, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x164, L { pre: 10, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x165, L { pre: 1, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x16A, L { pre: 0, string: false, post: 0, s98: true }), // IsDetectModeShowEnemy, 2
    (0x16B, L { pre: 0, string: false, post: 0, s98: true }), // CheckHireMercenary
    (0x16F, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x170, L { pre: 13, string: false, post: 0, s98: true }), // GetCampDonatedItemCount, 30
    (0x171, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 3
    (0x172, L { pre: 1, string: false, post: 0, s98: true }), // IsCharacter, 10
    (0x173, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 2
    (0x174, L { pre: 4, string: false, post: 0, s98: true }), // IsTargetOfOperatorDockingGimmick, 1
    (0x178, L { pre: 2, string: false, post: 0, s98: true }), // (unnamed), 7
    (0x17A, L { pre: 1, string: false, post: 0, s98: true }), // CheckTargetDropListToPushInventory
    (0x17F, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 4
    (0x187, L { pre: 2, string: false, post: 0, s98: true }), // CheckCurrentGlobalGameEvent, 83
    (0x188, L { pre: 4, string: false, post: 0, s98: true }), // CheckGamePlayVariable, 84
    (0x189, L { pre: 1, string: false, post: 0, s98: true }), // (unnamed), 4
    (0x194, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 3
    (0x19D, L { pre: 2, string: false, post: 0, s98: true }), // CheckFactionWantedLevel, 2
    (0x19E, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x1A0, L { pre: 0, string: false, post: 0, s98: true }), // IsMiniGamePlayable
    (0x1A2, L { pre: 2, string: false, post: 0, s98: true }), // CheckInventoryMaxSlotCount, 2
    (0x1A3, L { pre: 29, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x1A4, L { pre: 5, string: false, post: 0, s98: false }), // GetDifficultyOption, 2
    (0x1A6, L { pre: 6, string: false, post: 0, s98: true }), // (unnamed), 7
    (0x1A8, L { pre: 8, string: false, post: 0, s98: true }), // CheckOperationing, 4
    (0x1AA, L { pre: 13, string: false, post: 0, s98: true }), // GetCurrentOperationProgress, 6
    (0x1B5, L { pre: 1, string: false, post: 0, s98: true }), // IsMercenaryHiredCountExceeded, 1
    (0x1B8, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 8
    (0x1BC, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x1BE, L { pre: 4, string: false, post: 0, s98: true }), // HasSummonTag, 38
    (0x1C2, L { pre: 0, string: true, post: 9, s98: true }), // GetLevelGimmickLeftDropRollCount, 136
    (0x1C4, L { pre: 4, string: false, post: 0, s98: true }), // IsRestoreLevelGimmickItemPickedUp, 36
    (0x1C5, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x1C7, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 4
    (0x1D1, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x1D2, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 6
    (0x1D5, L { pre: 4, string: false, post: 0, s98: true }), // CheckManagementNeedItem, 80
    (0x1D6, L { pre: 0, string: false, post: 0, s98: true }), // IsManagementNeedsTarget, 1
    (0x1D7, L { pre: 0, string: false, post: 0, s98: true }), // IsManagementNeedsActor, 1
    (0x1D8, L { pre: 0, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x1DA, L { pre: 2, string: false, post: 0, s98: true }), // (unnamed), 1
    (0x1DF, L { pre: 4, string: false, post: 0, s98: true }), // (unnamed), 4
    (0x1E3, L { pre: 9, string: false, post: 0, s98: true }), // GetMercenaryHiredCount, 1
];

fn leaf(st: u16) -> Option<L> {
    LEAVES.iter().find(|(k, _)| *k == st).map(|(_, l)| *l)
}

/// The `Key` leaf (parser type 2): `u8 key type`, `u8`, then the key, whose
/// width the key type decides. No `+0x98`.
pub const KEY_LEAF: u16 = 0x11E;

/// The key width of a [`KEY_LEAF`] by its key type, the twin's
/// `key_leaf_width`.
fn key_leaf_width(t: u8) -> Option<usize> {
    Some(match t {
        29 => 0,
        48 | 68 | 70 | 81 | 82 | 84 | 90 | 95 | 106 | 117 => 1,
        1 | 3 | 19 | 28 | 83 => 2,
        0 | 2 | 13..=15 | 17 | 18 | 27 | 33 | 42 | 43 | 50 | 53 | 55 | 58 | 65 | 69 | 73 | 77 | 80 | 92 | 105 | 112 => 4,
        16 | 30 | 107 => 8,
        _ => return None,
    })
}

/// Translate 27311695 disk IDs to the stable reader IDs. Paired records
/// show 0x66 -> 0x67 and 0x8F -> 0x90. The earlier gap moves to 0x91.
/// Unknown IDs must never select a neighbouring reader.
pub fn cond_subtype(st: u16) -> Option<u16> {
    match st {
        0x66 | 0x91 => None,
        0x67..=0x90 => Some(st - 1),
        0x92.. => Some(st - 2),
        _ => Some(st),
    }
}

/// The condition-tree factory: `u8 kind`; 0 and 1 two children, 2 one, 3 a
/// leaf (`u16 subtype`, the subtype's `+0x80` reader, then its `+0x98`
/// reader). `leaf_seen` is handed every leaf's subtype in [`LEAVES`]
/// numbering, in stream order; pass `&mut |_| {}` to ignore them.
pub fn cond_node(r: &mut Cursor, depth: usize, leaf_seen: &mut dyn FnMut(u16)) -> Walked<()> {
    if depth > MAX_DEPTH {
        return Err(Stop { what: "condition tree too deep", at: r.at() });
    }
    let at = r.at();
    match r.u8()? {
        0 | 1 => {
            cond_node(r, depth + 1, leaf_seen)?;
            cond_node(r, depth + 1, leaf_seen)
        }
        2 => cond_node(r, depth + 1, leaf_seen),
        3 => {
            let st_at = r.at();
            let disk = r.u16()?;
            let st = cond_subtype(disk).ok_or(Stop { what: "unknown condition subtype", at: st_at })?;
            leaf_seen(st);
            let s98 = if st == 0x84 {
                // A u16 regioninfo list.
                r.skip_list(2)?;
                true
            } else if st == 0xE2 {
                // u8 present + (u8, opt_cond, string, string), u8, string, u16.
                if r.opt()? {
                    r.u8()?;
                    opt_cond(r, depth + 1, leaf_seen)?;
                    r.s()?;
                    r.s()?;
                }
                r.u8()?;
                r.s()?;
                r.u16()?;
                true
            } else if st == KEY_LEAF {
                let t_at = r.at();
                let t = r.u8()?;
                r.u8()?;
                r.skip(key_leaf_width(t).ok_or(Stop { what: "unknown Key condition key type", at: t_at })?)?;
                false
            } else {
                let l = leaf(st).ok_or(Stop { what: "unknown condition subtype", at: st_at })?;
                r.skip(l.pre)?;
                if l.string {
                    r.s()?;
                }
                r.skip(l.post)?;
                l.s98
            };
            if s98 && r.opt()? {
                r.s()?;
                r.skip(8 + 3)?;
            }
            Ok(())
        }
        _ => Err(Stop { what: "unknown condition node kind", at }),
    }
}

/// An optional condition: `u8 present`, `u8 present`, a condition tree, then
/// three `u8`. Returns whether a tree was there.
pub fn opt_cond(r: &mut Cursor, depth: usize, leaf_seen: &mut dyn FnMut(u16)) -> Walked<bool> {
    if !r.opt()? || !r.opt()? {
        return Ok(false);
    }
    cond_node(r, depth, leaf_seen)?;
    r.skip(3)?;
    Ok(true)
}

/// A scalar the walk found and where: `at` is its offset in the record, so a
/// load-time patch writes `value`'s replacement exactly there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct At<T> {
    pub at: usize,
    pub value: T,
}

/// The kind of a drop entry that pays an item (the target is an `iteminfo`
/// key). The `Pouches` and `Breakables` levers multiply these and nothing
/// else.
pub const DROP_KIND_ITEM: u8 = 0;

/// One drop entry (`DropInfoData`), as the dropset row stores it on disk:
/// `i64 keyRaw`, `u8 kind`, three optional conditions (`ownerCondition`,
/// `playerCondition`, `gimmickCachedTargetCondition`), `u32
/// dropTagNameHash`, four `i64` (weight, subPercent, min, max), `u16
/// enchantLevel`, then the target by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropEntry {
    pub kind: u8,
    /// The `u32` target of kinds 0..=6, 9 and 12 (for kind 0 the `iteminfo`
    /// key of the item paid); `None` for the kinds whose target is anything
    /// else.
    pub target: Option<u32>,
    pub weight: i64,
    /// The fewest of it a roll pays, and where.
    pub min: At<i64>,
    /// The most of it a roll pays, and where.
    pub max: At<i64>,
    /// How many of the three conditions are present.
    pub conditions: u8,
}

/// One drop entry, read off `r` (the twin's `drop_entry`).
pub fn drop_entry(r: &mut Cursor) -> Walked<DropEntry> {
    r.i64()?; // keyRaw
    let kind_at = r.at();
    let kind = r.u8()?;
    let mut conditions = 0u8;
    for _ in 0..3 {
        conditions += u8::from(opt_cond(r, 0, &mut |_| {})?);
    }
    r.skip(4)?; // dropTagNameHash
    let weight = r.i64()?;
    r.i64()?; // subPercent
    let min = At { at: r.at(), value: r.i64()? };
    let max = At { at: r.at(), value: r.i64()? };
    r.u16()?; // enchantLevel
    let mut target = None;
    match kind {
        0..=6 | 9 | 12 => target = Some(r.u32()?),
        // u64, u32, u32 character, u8, u8, u32 interaction, u64, four u8.
        7 | 8 | 15 => r.skip(8 + 4 + 4 + 2 + 4 + 8 + 4)?,
        10 => r.skip(8)?,
        11 => {}
        13 => r.skip(5)?,
        14 => {
            let sub_at = r.at();
            match r.u8()? {
                0 | 3 | 9 => r.skip(4)?,
                0x12 => {}
                _ => return Err(Stop { what: "unknown drop entry kind 14 sub-kind", at: sub_at }),
            }
        }
        16 => r.skip(4 + 4 + 2)?,
        17 => r.skip(2)?,
        _ => return Err(Stop { what: "unknown drop entry kind", at: kind_at }),
    }
    Ok(DropEntry { kind, target, weight, min, max, conditions })
}

/// `u8 present` + [`drop_entry`].
pub fn opt_drop(r: &mut Cursor) -> Walked<Option<DropEntry>> {
    if r.opt()? {
        drop_entry(r).map(Some)
    } else {
        Ok(None)
    }
}

/// A faction structure member (also the tail of a `factionnode` event list
/// element), the twin's `member`.
pub fn member(r: &mut Cursor) -> Walked<()> {
    r.skip(1 + 4 * 5 + 1 + 4 + 2 + 4 + 1 + 1 + 4 + 4 + 3 + 8)?;
    r.skip_keys()?;
    r.skip(1 + 4 + 8 + 4 + 8)?;
    r.skip_keys()?;
    r.u32()?;
    r.skip_keys()?;
    r.skip(8)?;
    r.skip_keys()?;
    r.skip_list(2)?;
    r.skip(12 + 5 + 4 + 1 + 4 + 4)?;
    r.ls()?;
    r.u32()?;
    r.s().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_reads_little_endian_and_stops_at_the_end() {
        let b = [1u8, 2, 0, 3, 0, 0, 0, 9];
        let mut r = Cursor::new(&b, 0);
        assert_eq!(r.u8(), Ok(1));
        assert_eq!(r.u16(), Ok(2));
        assert_eq!(r.u32(), Ok(3));
        assert_eq!(r.at(), 7);
        assert_eq!(r.u16().map_err(|s| s.at), Err(7), "a read past the end stops where it started");
        assert_eq!(r.u8(), Ok(9));
        assert!(r.at_end());
        assert!(r.u8().is_err());
    }

    #[test]
    fn a_count_larger_than_what_is_left_is_refused() {
        let mut b = 3u32.to_le_bytes().to_vec();
        b.extend_from_slice(&[0, 0, 0]);
        assert_eq!(Cursor::new(&b, 0).n(), Ok(3));
        b.pop();
        assert_eq!(Cursor::new(&b, 0).n().map_err(|s| s.what), Err("implausible list count"));
        let huge = u32::MAX.to_le_bytes();
        assert!(Cursor::new(&huge, 0).n().is_err());
    }

    #[test]
    fn present_bytes_are_strict() {
        assert_eq!(Cursor::new(&[0], 0).opt(), Ok(false));
        assert_eq!(Cursor::new(&[1], 0).opt(), Ok(true));
        assert!(Cursor::new(&[2], 0).opt().is_err());
    }

    /// A leaf of `CompleteQuest` (0x46: four bytes, then the shared `+0x98`
    /// reader), an AND of two of them, and the subtypes reported in order.
    #[test]
    fn condition_trees_walk_and_report_their_leaves() {
        let leaf = |st: u16| {
            let mut v = vec![3u8];
            v.extend_from_slice(&st.to_le_bytes());
            v.extend_from_slice(&[7, 0, 0, 0]);
            v.push(0); // +0x98 absent
            v
        };
        let mut tree = vec![0u8];
        tree.extend(leaf(0x46));
        tree.extend(leaf(0x04D));
        let mut opt = vec![1u8, 1];
        opt.extend(&tree);
        opt.extend_from_slice(&[0, 0, 0]);
        let mut seen = Vec::new();
        let mut r = Cursor::new(&opt, 0);
        assert_eq!(opt_cond(&mut r, 0, &mut |s| seen.push(s)), Ok(true));
        assert!(r.at_end());
        assert_eq!(seen, vec![0x46, 0x4D]);
        // An absent condition is one byte (or two, present-then-absent).
        let mut r = Cursor::new(&[0u8], 0);
        assert_eq!(opt_cond(&mut r, 0, &mut |_| {}), Ok(false));
        assert!(r.at_end());
        // An unknown subtype fails the walk rather than being misread.
        let mut bad = vec![1u8, 1, 3];
        bad.extend_from_slice(&0x1FFFu16.to_le_bytes());
        assert!(opt_cond(&mut Cursor::new(&bad, 0), 0, &mut |_| {}).is_err());
        assert_eq!(cond_subtype(0x66), None);
        assert_eq!(cond_subtype(0x67), Some(0x66));
        assert_eq!(cond_subtype(0x90), Some(0x8F));
        assert_eq!(cond_subtype(0x13F), Some(0x13D));
        // The second gap has shifted by one ID.
        assert_eq!(cond_subtype(0x92), Some(0x90));
        assert_eq!(cond_subtype(0x91), None);
        assert_eq!(cond_subtype(0x46), Some(0x46));
    }

    #[test]
    fn a_tree_deeper_than_the_cap_fails_without_recursing_further() {
        let mut b = vec![2u8; MAX_DEPTH + 10];
        b.push(3);
        assert_eq!(
            cond_node(&mut Cursor::new(&b, 0), 0, &mut |_| {}).map_err(|s| s.what),
            Err("condition tree too deep")
        );
    }

    fn entry(kind: u8, min: i64, max: i64) -> Vec<u8> {
        let mut v = 77i64.to_le_bytes().to_vec();
        v.push(kind);
        v.extend_from_slice(&[0, 0, 0]); // three absent conditions
        v.extend_from_slice(&0xABCDu32.to_le_bytes());
        v.extend_from_slice(&500i64.to_le_bytes());
        v.extend_from_slice(&0i64.to_le_bytes());
        v.extend_from_slice(&min.to_le_bytes());
        v.extend_from_slice(&max.to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes());
        v
    }

    #[test]
    fn a_drop_entry_reports_where_its_amounts_are() {
        let mut b = entry(0, 2, 5);
        b.extend_from_slice(&123_456u32.to_le_bytes());
        let mut r = Cursor::new(&b, 0);
        let e = drop_entry(&mut r);
        assert!(r.at_end());
        let e = e.ok();
        assert_eq!(
            e,
            Some(DropEntry {
                kind: 0,
                target: Some(123_456),
                weight: 500,
                min: At { at: 8 + 1 + 3 + 4 + 16, value: 2 },
                max: At { at: 8 + 1 + 3 + 4 + 24, value: 5 },
                conditions: 0,
            })
        );
        // Kind 11 has no target; an unknown kind stops.
        let b = entry(11, 1, 1);
        assert_eq!(drop_entry(&mut Cursor::new(&b, 0)).map(|e| e.target), Ok(None));
        let b = entry(99, 1, 1);
        assert!(drop_entry(&mut Cursor::new(&b, 0)).is_err());
    }

    #[test]
    fn every_leaf_in_the_table_is_unique() {
        let mut ks: Vec<u16> = LEAVES.iter().map(|(k, _)| *k).collect();
        let n = ks.len();
        ks.sort_unstable();
        ks.dedup();
        assert_eq!(ks.len(), n);
        assert!(n > 150, "the table was copied whole ({n})");
    }
}
