//! `gimmickinfo` walked from its key to the record end, the head of
//! `interactioninfo`, and the drop-entry reader both share: the layouts
//! `gen-containers` and `gen-dropsets` read.
//!
//! A port of `analysis/gimmick_tail.py`'s `walk()` (the record deserialiser
//! `0x14170A4E0`, read in the same stream order through the same
//! sub-readers), its `drop_entry()` and its `interaction_flags()`.
//!
//! [`gimmick`] stops after `tags`, which is all `gen-containers` needs; three
//! checks stand in there for the record-end check, on every one of the 14218
//! records of builds 26636972 and 26949954 (14210 on 26361232..26480954):
//!
//! - `gimmickName`, the localised string right after the overrides and the
//!   property list, carries the table key `(record key << 32) | 0x200`, so a
//!   single byte misread anywhere in the overrides fails the record;
//! - every optional-field present byte read on the way is 0 or 1 (the Python
//!   walk accepts any non-zero byte; this one refuses);
//! - the byte after `tags`, `triggerVolumeGroupDataList`'s present byte, is 0
//!   or 1 as well.
//!
//! [`full`] carries on from there to the last byte and fails a record whose
//! walk does not end exactly on it, the check `gimmick_tail.checks()` makes.
//!
//! A condition subtype, trigger handler type or drop-entry kind the walk does
//! not know fails the record instead of being misread, as in the Python.
//!
//! 26949954 changed four things the walks read past the record's prefix
//! (`crate::records::prefix`): every drop entry carries its three conditions
//! inline instead of as `conditioninfo` keys, and lost the `u8` 26636972 had
//! put after `enchantLevel` ([`drop_entry`]); an interaction override lost
//! its dialogset `u32` ([`interaction_override`]); `GimmickInfo` gained two
//! one-byte fields before `respawnTimeSeconds`; and the ForceField trigger
//! handler's sub-type 4 payload grew from 82 to 90 bytes (two `f32`, -1.0 and
//! 2.0 on the 11 records that carry one, at payload `+18` and `+72` in
//! 26636972 terms; no field name says what they are). Inline conditions
//! brought far more leaf subtypes into the walks than gimmickinfo used;
//! [`LEAVES`] says how their readers were measured.

/// A walk failure, said in words. The Python's `Stop`.
pub type Stop = String;

/// `gimmickName`'s localised-string column.
pub const GIMMICK_NAME_COLUMN: u64 = 0x200;

/// Cursor over one record's bytes; every method reads what the named game
/// reader reads.
pub struct R<'a> {
    d: &'a [u8],
    pub o: usize,
}

impl<'a> R<'a> {
    pub fn new(d: &'a [u8], o: usize) -> Self {
        Self { d, o }
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8], Stop> {
        let end = self.o.checked_add(n).ok_or("offset overflow")?;
        let b = self.d.get(self.o..end).ok_or_else(|| format!("read of {n} bytes at {} past the record end", self.o))?;
        self.o = end;
        Ok(b)
    }

    pub fn u8(&mut self) -> Result<u8, Stop> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16, Stop> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().map_err(|_| "u16")?))
    }

    pub fn u32(&mut self) -> Result<u32, Stop> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| "u32")?))
    }

    pub fn u64(&mut self) -> Result<u64, Stop> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| "u64")?))
    }

    pub fn i64(&mut self) -> Result<i64, Stop> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().map_err(|_| "i64")?))
    }

    /// Whether every byte of the record has been read.
    pub fn at_end(&self) -> bool {
        self.o == self.d.len()
    }

    /// `u32 n` x `u32`: a key list (the Python's `keys()`).
    pub fn keys(&mut self) -> Result<Vec<u32>, Stop> {
        let n = self.n()?;
        (0..n).map(|_| self.u32()).collect()
    }

    /// `u32 n` x element, skipping each element with `f`.
    pub fn each(&mut self, mut f: impl FnMut(&mut Self) -> Result<(), Stop>) -> Result<(), Stop> {
        for _ in 0..self.n()? {
            f(self)?;
        }
        Ok(())
    }

    /// `u8 present` + `u32 n` x element (the `0x17494..`-style optional list
    /// readers, the Python's `olst()`).
    pub fn oeach(&mut self, f: impl FnMut(&mut Self) -> Result<(), Stop>) -> Result<(), Stop> {
        if self.opt()? {
            self.each(f)?;
        }
        Ok(())
    }

    pub fn skip(&mut self, n: usize) -> Result<(), Stop> {
        self.take(n).map(|_| ())
    }

    /// `0x1601490` (and `0x1601780`, which hashes it): `u32` length, bytes.
    pub fn s(&mut self) -> Result<&'a [u8], Stop> {
        let n = self.u32()? as usize;
        self.take(n)
    }

    /// `0x149F270`, a localised string: `u8 kind`, `u64 (recordKey << 32 |
    /// column)`, then a string (the key in decimal). Returns the table key.
    pub fn ls(&mut self) -> Result<u64, Stop> {
        self.skip(1)?;
        let k = self.u64()?;
        self.s()?;
        Ok(k)
    }

    /// The `u8` present byte an optional-pointer reader puts first. Strict:
    /// anything but 0 or 1 is a misread.
    pub fn opt(&mut self) -> Result<bool, Stop> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            b => Err(format!("present byte {b} at {}", self.o - 1)),
        }
    }

    /// A list count, held to the Python's plausibility bound.
    pub fn n(&mut self) -> Result<usize, Stop> {
        let v = self.u32()?;
        if v > 100_000 {
            return Err(format!("implausible count {v}"));
        }
        Ok(v as usize)
    }
}

/// What one condition leaf's `+0x80` reader takes: `pre` bytes, then (when
/// `string`) a `u32`-length string, then `post` bytes; and whether its
/// `+0x98` reader is the shared `0x142412E20` one (`u8 present` + string, 8
/// bytes, three `u8`) rather than nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct L {
    pre: usize,
    string: bool,
    post: usize,
    s98: bool,
}

/// Condition leaf subtype -> its reader, in the numbering [`cond_subtype`]
/// maps the on-disk subtype into. The subtypes marked `gimmick_tail` are
/// `analysis/gimmick_tail.py`'s `COND`, each read off its decompiled reader.
/// The rest were measured, not decompiled: 26949954 inlined the conditions
/// that `dropsetinfo`, `factionnode` and the drop entries used to name by
/// `conditioninfo` key, and those trees use far more subtypes than
/// gimmickinfo did. Each width here is the one that makes every 26636972
/// `conditioninfo` tree using that subtype parse to the tree's last byte
/// (the record then ends in three bytes and its `originalString`, which is
/// what bounds the tree); the name is the function the record's
/// `originalString` calls when the tree is that one leaf, and the number is
/// how many leaves of the subtype the trees that parse carry (8467 of the
/// 10831 records; the rest use the parser-type 4 and 5 node kinds, or the
/// [`KEY_LEAF`] subtype's types the table did not show). 26949954's own
/// `conditioninfo` kept 8262 of those records byte for byte, so the
/// numbering did not move. A width that is wrong surfaces as a walk that
/// does not end on its record's last byte.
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

/// The `Key` leaf (`KnowledgeKey(..)`, `QuestKey(..)`, `ItemKey(..)` and so
/// on, parser type 2): `u8 key type`, `u8`, then the key, whose width the key
/// type decides. No `+0x98`.
const KEY_LEAF: u16 = 0x11E;

/// The key width of a [`KEY_LEAF`] by its key type, measured as [`LEAVES`]
/// was (every 26636972 one-leaf tree of each type).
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
fn cond_subtype(st: u16) -> Option<u16> {
    match st {
        0x66 | 0x91 => None,
        0x67..=0x90 => Some(st - 1),
        0x92.. => Some(st - 2),
        _ => Some(st),
    }
}

/// The condition-tree factory `0x142631AF0`: `u8 kind`; 0 and 1 two
/// children, 2 one, 3 a leaf (`u16 subtype`, the subtype's `+0x80` reader,
/// then its `+0x98` reader: `u8 present` + string, 8 bytes, three `u8`).
pub fn cond_node(r: &mut R, depth: usize) -> Result<(), Stop> {
    if depth > 64 {
        return Err("condition tree deeper than 64".into());
    }
    match r.u8()? {
        0 | 1 => {
            cond_node(r, depth + 1)?;
            cond_node(r, depth + 1)
        }
        2 => cond_node(r, depth + 1),
        3 => {
            let disk = r.u16()?;
            let st = cond_subtype(disk).ok_or_else(|| format!("condition subtype 0x{disk:X} on disk"))?;
            let s98 = if st == 0x84 {
                // 0x14243A1D0 = 0x14172BD00: a u16 regioninfo list.
                let n = r.n()?;
                r.skip(2 * n)?;
                true
            } else if st == 0xE2 {
                // 0x14244EA80: 0x14248EA70 (u8 present + 0x1425D8090: u8,
                // opt_cond, string, string), u8, string, u16.
                if r.opt()? {
                    r.u8()?;
                    opt_cond(r, depth + 1)?;
                    r.s()?;
                    r.s()?;
                }
                r.u8()?;
                r.s()?;
                r.u16()?;
                true
            } else if st == KEY_LEAF {
                let t = r.u8()?;
                r.u8()?;
                r.skip(key_leaf_width(t).ok_or_else(|| format!("Key condition of key type {t}"))?)?;
                false
            } else {
                let l = leaf(st).ok_or_else(|| format!("condition subtype 0x{disk:X} on disk"))?;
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
        k => Err(format!("condition kind {k}")),
    }
}

/// `0x14172C060 -> 0x142490850`: `u8 present`, `u8 present`, a condition
/// tree, then three `u8`.
pub fn opt_cond(r: &mut R, depth: usize) -> Result<(), Stop> {
    if !r.opt()? || !r.opt()? {
        return Ok(());
    }
    cond_node(r, depth)?;
    r.skip(3)
}

/// `0x141713840`, one interaction override: `u32 interaction`, a localised
/// string, `u32`, a list of `(string, u32)`, a list of (four strings, 36
/// bytes), a condition list (`opt_cond, opt_cond`, 11 bytes), a list of 28-byte
/// elements, a `u32` key list, `u32 dropset`, five `u8`. Returns the
/// interaction key and the dropset key (`interactionDropSetOverrideData`, 0
/// on every override of build 26361232). Through 26636972 a `u32`
/// (`interactionDialogSetOverrideData`, a dialogset key) sat before the
/// dropset; 26949954 dropped the field.
pub fn interaction_override(r: &mut R) -> Result<(u32, u32), Stop> {
    let interaction = r.u32()?;
    r.ls()?;
    r.u32()?;
    for _ in 0..r.n()? {
        r.s()?;
        r.u32()?;
    }
    for _ in 0..r.n()? {
        for _ in 0..4 {
            r.s()?;
        }
        r.skip(4 + 12 + 8 + 12)?;
    }
    for _ in 0..r.n()? {
        opt_cond(r, 0)?;
        opt_cond(r, 0)?;
        r.skip(1 + 4 + 4 + 1 + 1)?;
    }
    let n = r.n()?;
    r.skip(28 * n)?;
    let n = r.n()?;
    r.skip(4 * n)?;
    let dropset = r.u32()?;
    r.skip(5)?;
    Ok((interaction, dropset))
}

/// What `gen-containers` needs out of a `gimmickinfo` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gimmick {
    /// The interaction key of every present override, in order.
    pub interactions: Vec<u32>,
    /// Each present override's `interactionDropSetOverrideData` dropset key,
    /// in the same order (0 = none).
    pub override_dropsets: Vec<u32>,
    pub tags: Vec<String>,
}

/// The record's fields, after its prefix (`crate::records::prefix`): the
/// cursor and the record's own name when it still carries one.
fn fields<'a>(rec: &'a [u8], key: u32, index: usize) -> Result<(Option<String>, R<'a>), Stop> {
    let p = crate::records::prefix(rec, 4, u64::from(key), index)
        .ok_or_else(|| format!("record {index} does not open with key {key} and its index, nor with a name and key {key}"))?;
    Ok((p.name, R::new(rec, p.fields)))
}

/// The walk from the key through `tags`, leaving the cursor on
/// `triggerVolumeGroupDataList`'s present byte. See [`gimmick`].
fn head<'a>(rec: &'a [u8], key: u32, index: usize) -> Result<(Gimmick, R<'a>), Stop> {
    let (_, mut r) = fields(rec, key, index)?;
    r.u8()?; // isBlocked
    r.s()?; // prefabPath
    let mut interactions = Vec::new();
    let mut override_dropsets = Vec::new();
    if r.opt()? {
        for _ in 0..r.n()? {
            if r.opt()? {
                let (i, d) = interaction_override(&mut r)?;
                interactions.push(i);
                override_dropsets.push(d);
            }
        }
    }
    let n = r.n()?; // propertyList
    r.skip(4 * n)?;
    let lk = r.ls()?; // gimmickName
    if lk != (u64::from(key) << 32) | GIMMICK_NAME_COLUMN {
        return Err(format!("gimmickName table key {lk:#x} is not ({key} << 32) | {GIMMICK_NAME_COLUMN:#x}"));
    }
    r.s()?; // devMemo
    r.u64()?; // logoutTimeAfterBreak
    if r.opt()? {
        r.skip(12 + 2)?; // remoteCatchable
    }
    if r.opt()? {
        for _ in 0..r.n()? {
            r.s()?;
            r.s()?; // chartParameters
        }
    }
    let mut tags = Vec::new();
    if r.opt()? {
        for _ in 0..r.n()? {
            let t = r.s()?;
            tags.push(String::from_utf8(t.to_vec()).map_err(|_| "a tag is not UTF-8")?);
        }
    }
    Ok((Gimmick { interactions, override_dropsets, tags }, r))
}

/// Walk a `gimmickinfo` record from its prefix (`u32 key, u32 index` on
/// 26949954, `u32 name_len, name, u32 key` through 26636972; `index` is the
/// record's index in the table) through `tags`: `u8 isBlocked`,
/// `prefabPath`, the interaction overrides (`u8 present`, `u32 n` x (`u8
/// present` + override)), `propertyList` (`u32` keys), `gimmickName`
/// (localised, checked), `devMemo`, `u64 logoutTimeAfterBreak`,
/// `remoteCatchable` (`u8 present` + 14 bytes), `chartParameters` (`u8
/// present` + `u32 n` x two strings), `tags` (`u8 present` + `u32 n` x
/// string), then the next present byte is checked.
pub fn gimmick(rec: &[u8], key: u32, index: usize) -> Result<Gimmick, Stop> {
    let (g, mut r) = head(rec, key, index)?;
    // triggerVolumeGroupDataList's present byte: not walked, only checked.
    match r.u8()? {
        0 | 1 => {}
        b => return Err(format!("the byte after tags reads {b}, not a present byte")),
    }
    Ok(g)
}

/// What `gen-dropsets` needs out of a `gimmickinfo` record walked to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Full {
    pub head: Gimmick,
    /// `dropSetInfoList` (`+0x120`): the dropset keys, in order.
    pub dropsets: Vec<u32>,
    /// `dropInfoDataList` (`+0x128`) entries of kind 0 (items).
    pub drop_items: usize,
    /// `productData`'s dropset (`+0x200`), when present.
    pub product_dropset: Option<u32>,
    /// `breakableObjectInfo` (`+0x2CA`), a `breakableobjectinfo` key.
    pub breakable: u16,
}

/// One drop entry (`DropInfoData`, FINDINGS 2.7): `i64 keyRaw`, `u8 kind`,
/// three conditions (`ownerCondition`, `playerCondition`,
/// `gimmickCachedTargetCondition`, each an [`opt_cond`]: one zero byte when
/// absent), `u32 dropTagNameHash`, four `i64` (weight, subPercent, min, max),
/// `u16 enchantLevel`, then the target by kind. Returns the parts
/// `gen-dropsets` reads.
///
/// 26949954 replaced the three `u32` conditioninfo keys with the inline
/// condition trees (the fields lost their `Info` suffix; the parsed offsets
/// went from `+4`/`+6`/`+8` to `+8`/`+16`/`+24`) and removed the unnamed `u8`
/// 26636972 had added after `enchantLevel`. An entry with no condition is 9
/// bytes shorter than on 26636972, and one with a condition is as long as its
/// trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropEntry {
    pub kind: u8,
    pub weight: i64,
    pub min: i64,
    pub max: i64,
}

/// The kind of a drop entry that pays an item (`entry+0x60 == 0`, FINDINGS
/// 2.7).
pub const DROP_KIND_ITEM: u8 = 0;

pub fn drop_entry(r: &mut R) -> Result<DropEntry, Stop> {
    r.i64()?;
    let kind = r.u8()?;
    for _ in 0..3 {
        opt_cond(r, 0)?;
    }
    r.skip(4)?; // dropTagNameHash
    let weight = r.i64()?;
    r.i64()?;
    let min = r.i64()?;
    let max = r.i64()?;
    r.u16()?; // enchantLevel
    match kind {
        0..=6 | 9 | 12 => r.skip(4)?,
        // 0x1416F1860: 8 bytes, u32, u32 character, u8, u8, u32 interaction,
        // 8 bytes, four u8.
        7 | 8 | 15 => r.skip(8 + 4 + 4 + 2 + 4 + 8 + 4)?,
        10 => r.skip(8)?,
        11 => {}
        13 => r.skip(5)?,
        14 => match r.u8()? {
            0 | 3 | 9 => r.skip(4)?,
            0x12 => {}
            sub => return Err(format!("drop entry kind 14 sub {sub}")),
        },
        16 => r.skip(4 + 4 + 2)?,
        17 => r.skip(2)?,
        k => return Err(format!("drop entry kind {k}")),
    }
    Ok(DropEntry { kind, weight, min, max })
}

/// `0x1424AC820`: `u8 present` + [`drop_entry`].
pub fn opt_drop(r: &mut R) -> Result<Option<DropEntry>, Stop> {
    if r.opt()? {
        drop_entry(r).map(Some)
    } else {
        Ok(None)
    }
}

/// `0x141601C80`: 12 bytes, 16 bytes, 12 bytes.
const V40: usize = 40;

/// `TriggerGamePlayEventHandlerData_ForceField` `+0x2A8` = `0x14252C470`.
fn trig_forcefield(r: &mut R) -> Result<(), Stop> {
    r.skip(12)?;
    let sub = r.u8()?;
    r.skip(4 + 4 + 5)?;
    r.keys()?;
    r.skip(20)?;
    r.skip(match sub {
        0..=3 => 50,
        4 => 90,
        5 => 5,
        7 => 12,
        8 => 38,
        9 => 16,
        _ => 0,
    })
}

/// One `triggerVolumeGroupDataList` element (`0x1425250A0`): string, string
/// list, shapes, handlers (each `u8 present`, string list, `u8`, `u8
/// has-handler` + `u8 type` + the type's `+0x2A8` reader, `u64`), four `u8`.
fn trigger_volume_group(r: &mut R) -> Result<(), Stop> {
    r.s()?;
    r.each(|r| r.s().map(|_| ()))?;
    r.each(|r| {
        r.u8()?;
        r.skip(V40)?;
        r.s()?;
        r.s()?;
        r.skip(1 + 12 + 12 + 2)
    })?;
    r.each(|r| {
        if !r.opt()? {
            return Ok(());
        }
        r.each(|r| r.s().map(|_| ()))?;
        r.u8()?;
        if r.opt()? {
            match r.u8()? {
                0 => r.skip(V40 + 4 * 7 + 1)?, // Gimmick
                1 | 4 | 6 | 7 => {}            // IgnoreFallingDamage, MoveSync, TriggerRegionInfo, ElementalArea
                2 => r.skip(8)?,               // ApplyPassiveSkillToTarget
                3 => trig_forcefield(r)?,      // ForceField
                5 => {
                    r.s()?; // DetectTriggerExpansion
                }
                8 => r.skip(12)?, // Gravity
                t => return Err(format!("trigger handler type {t}")),
            }
        }
        r.skip(8)
    })?;
    r.skip(4)
}

/// `0x14CF75900`: string, `u8 kind`, a payload by kind, `u8`.
fn trig_check(r: &mut R) -> Result<(), Stop> {
    r.s()?;
    match r.u8()? {
        0 | 2 | 3 | 4 | 6 | 7 | 8 => r.skip(4)?,
        1 | 5 | 9 => r.skip(2)?,
        _ => {}
    }
    r.skip(1)
}

/// `0x141767EE0` element: `u32`, three `u8`, a list (two string lists, two
/// strings, 23 bytes), `u8`.
fn attach_target(r: &mut R) -> Result<(), Stop> {
    r.skip(4 + 3)?;
    r.each(|r| {
        r.each(|r| r.s().map(|_| ()))?;
        r.each(|r| r.s().map(|_| ()))?;
        r.s()?;
        r.s()?;
        r.skip(1 + 12 + 8 + 2)
    })?;
    r.skip(1)
}

/// `0x1416F46E0`.
fn summon_gimmick(r: &mut R) -> Result<(), Stop> {
    r.skip(8 + 24)?;
    for _ in 0..6 {
        r.s()?;
    }
    r.skip(16 + 4 + 1 + 16 + 4 + 7)?;
    let n = r.n()?;
    r.skip(10 * n)
}

/// `0x1416F3C10`.
fn summon_character(r: &mut R) -> Result<(), Stop> {
    let n = r.n()?;
    r.skip(4 * n)?;
    opt_cond(r, 0)?;
    r.skip(4 + 2 + 12 + 4 + 1)?;
    r.s()?;
    r.s()?;
    r.skip(3 + 8 + 16 + 2)?;
    r.s()?;
    r.s()?;
    r.skip(2 + 4 + 16 + 4 + 4 + 1 + 4)?;
    r.u32()?;
    r.s()?;
    r.skip(1 + 2 + 8)?;
    r.s()?;
    r.skip(8 + 1 + 4)?;
    r.s()?;
    r.skip(5 + 8 + 4 + 4 + 2 + 4 + 4 + 1 + 4 + 2)
}

/// `0x14B2913A0`.
fn summon_item(r: &mut R) -> Result<(), Stop> {
    r.skip(4 + 2 + 24)?;
    r.s()?;
    r.skip(16 + 4 + 3)?;
    r.keys()?;
    r.skip(4 + 2)
}

/// `0x1416F13B0`: four `u32`, string, 9 bytes, `u32`, a localised string, 36
/// bytes.
fn inspect(r: &mut R) -> Result<(), Stop> {
    r.skip(16)?;
    r.s()?;
    r.skip(9 + 4)?;
    r.ls()?;
    r.skip(36)
}

/// `0x1417094C0`.
fn summon_random(r: &mut R) -> Result<(), Stop> {
    r.s()?;
    r.each(|r| {
        r.skip(4 + 2 + 4 + 8 + 1)?;
        r.s()?;
        r.skip(4)
    })?;
    r.skip(8 + 2 + 4 + 4)
}

/// `0x141709730`.
fn elemental_area(r: &mut R) -> Result<(), Stop> {
    r.skip(4 + 1 + 4 + 2 + V40 + 8 + 4 + 5 + 4 + 4 + 1 + 4)
}

/// `0x1416F25F0`: a condition, 8 bytes.
fn cond_val(r: &mut R) -> Result<(), Stop> {
    opt_cond(r, 0)?;
    r.skip(8)
}

/// `0x1417703C0`.
fn minigame(r: &mut R) -> Result<(), Stop> {
    r.u32()?;
    if !r.opt()? {
        return Ok(());
    }
    r.u16()?;
    let n = r.n()?;
    r.skip(28 * n)?;
    let n = r.n()?;
    r.skip(28 * n)?;
    r.u32()?;
    if r.opt()? {
        opt_cond(r, 0)?;
        r.each(|r| {
            cond_val(r)?;
            r.skip(4 + 4 + 2 + 1 + 1 + 4)?;
            if r.opt()? {
                r.skip(8)?;
            }
            Ok(())
        })?;
        let n = r.n()?;
        r.skip(8 * n)?;
        r.each(|r| {
            cond_val(r)?;
            r.skip(8)
        })?;
        r.each(|r| {
            cond_val(r)?;
            r.skip(8)
        })?;
    }
    r.u32()?;
    if r.opt()? {
        r.skip(28)?;
    }
    r.u32()?;
    let n = r.n()?;
    r.skip(12 * n)
}

/// `0x1417054D0`, one faction structure member (also a `factionnode` event
/// list element's tail).
pub fn member(r: &mut R) -> Result<(), Stop> {
    r.skip(1 + 4 * 5 + 1 + 4 + 2 + 4 + 1 + 1 + 4 + 4 + 3 + 8)?;
    r.keys()?;
    r.skip(1 + 4 + 8 + 4 + 8)?;
    r.keys()?;
    r.u32()?;
    r.keys()?;
    r.skip(8)?;
    r.keys()?;
    let n = r.n()?;
    r.skip(2 * n)?;
    r.skip(12 + 5 + 4 + 1 + 4 + 4)?;
    r.ls()?;
    r.u32()?;
    r.s().map(|_| ())
}

/// `0x141709CF0`.
fn faction_structure(r: &mut R) -> Result<(), Stop> {
    r.ls()?;
    r.ls()?;
    r.s()?;
    r.u32()?;
    for _ in 0..2 {
        r.keys()?;
        r.each(member)?;
    }
    r.skip(2)
}

/// Walk a `gimmickinfo` record from its key to its last byte, in the order
/// of `0x14170A4E0` (`gimmick_tail.py` `walk()`, FINDINGS 7.6), and fail it
/// unless the walk ends exactly on the record end.
pub fn full(rec: &[u8], key: u32, index: usize) -> Result<Full, Stop> {
    let (head, mut r) = head(rec, key, index)?;
    // +0x80 triggerVolumeGroupDataList: opt, list (u8 present + group).
    if r.opt()? {
        r.each(|r| if r.opt()? { trigger_volume_group(r) } else { Ok(()) })?;
    }
    r.oeach(trig_check)?; // +0x88
    // +0x90: opt, list (u8 present, list (40 bytes, u32, u8)).
    r.oeach(|r| {
        if r.opt()? {
            let n = r.n()?;
            r.skip(n * (V40 + 4 + 1))?;
        }
        Ok(())
    })?;
    // +0x98 gimmickOnTimeGroupDataList: opt, list (u32, list 16 bytes, u8).
    r.oeach(|r| {
        r.u32()?;
        let n = r.n()?;
        r.skip(16 * n)?;
        r.skip(1)
    })?;
    r.oeach(|r| r.skip(4))?; // +0xA0 transmutationMaterialGimmickList
    r.oeach(|r| r.skip(4))?; // +0xA8 transmutationMaterialItemList
    r.oeach(|r| r.skip(2 + 4))?; // +0xB0 transmutationMaterialItemGroupList
    // +0xB8 controlMaterialParamValueList: (u8, u8, u32, u8, string, u8, 16).
    r.oeach(|r| {
        r.skip(1 + 1 + 4 + 1)?;
        r.s()?;
        r.skip(1 + 16)
    })?;
    r.oeach(|r| r.skip(4 * 5 + 2))?; // +0xC0 growthDataList
    // +0xC8 attackImpulseCompleteData: u8, list (u32, u32); not optional.
    r.u8()?;
    let n = r.n()?;
    r.skip(8 * n)?;
    r.skip(8 + 8)?; // +0xE0, +0xE8 battery capacities
    // +0xF0 .. +0x118: six optional fixed-size fields.
    for n in [49, 12, 32, 17, 20, 12] {
        if r.opt()? {
            r.skip(n)?;
        }
    }
    // +0x120 dropSetInfoList: opt, list (u32 dropset, u32 hash).
    let mut dropsets = Vec::new();
    r.oeach(|r| {
        dropsets.push(r.u32()?);
        r.skip(4)
    })?;
    // +0x128 dropInfoDataList: opt, list (u8 present + drop entry, u32).
    let mut drop_items = 0usize;
    r.oeach(|r| {
        if let Some(e) = opt_drop(r)? {
            drop_items += usize::from(e.kind == DROP_KIND_ITEM);
        }
        r.skip(4)
    })?;
    opt_drop(&mut r)?; // +0x130 buyableDropItem
    // +0x138 transformSetList: opt, list (u32, list (u32, u32)).
    r.oeach(|r| {
        r.u32()?;
        let n = r.n()?;
        r.skip(8 * n)
    })?;
    r.oeach(attach_target)?; // +0x140
    r.oeach(|r| r.skip(4))?; // +0x148 targetSealPartGimmickInfoList
    // +0x150 eventKeyGuideList: (u32, u32, u32, list u32, u32).
    r.oeach(|r| {
        r.skip(12)?;
        r.keys()?;
        r.skip(4)
    })?;
    if r.opt()? {
        // +0x158 socketFindDataList: two (u8, u32, string).
        for _ in 0..2 {
            r.skip(5)?;
            r.s()?;
        }
    }
    if r.opt()? {
        // +0x160 gimmickNodeData: string, string, three u32.
        r.s()?;
        r.s()?;
        r.skip(12)?;
    }
    r.oeach(|r| {
        summon_gimmick(r)?;
        r.skip(4)
    })?; // +0x168
    r.oeach(|r| {
        summon_character(r)?;
        r.skip(4)
    })?; // +0x170
    r.oeach(|r| {
        summon_item(r)?;
        r.skip(4)
    })?; // +0x178
    r.oeach(summon_random)?; // +0x180
    r.oeach(inspect)?; // +0x188
    r.oeach(|r| r.skip(0x104))?; // +0x190 propertyConditionStringListForDebug
    r.oeach(|r| r.s().map(|_| ()))?; // +0x198 stickToObjectSocketList
    r.oeach(|r| r.s().map(|_| ()))?; // +0x1A0 pushObjectSocketList
    if r.opt()? {
        // +0x1A8 sealData: price list (u32, i64, u32, u32), localised, u32.
        let n = r.n()?;
        r.skip(20 * n)?;
        r.ls()?;
        r.skip(4)?;
    }
    // +0x1B0 dialogDataList: (list (u16, localised), u8).
    r.oeach(|r| {
        r.each(|r| {
            r.skip(2)?;
            r.ls().map(|_| ())
        })?;
        r.skip(1)
    })?;
    r.skip(4)?; // +0x1B8 defaultAliasName
    // +0x1C0 weakPointEffectDataList: (u32, string, 24 bytes).
    r.oeach(|r| {
        r.skip(4)?;
        r.s()?;
        r.skip(24)
    })?;
    r.oeach(elemental_area)?; // +0x1C8
    r.oeach(elemental_area)?; // +0x1D0
    // +0x1D8 physicsTriggerDataList: (string, string, u32, u32).
    r.oeach(|r| {
        r.s()?;
        r.s()?;
        r.skip(8)
    })?;
    r.oeach(|r| r.skip(8 + V40))?; // +0x1E0 trafficBoxDataList
    r.oeach(minigame)?; // +0x1E8
    // +0x1F0 lookAtDataList: (string, u32 x3, u8, string, 12 bytes).
    r.oeach(|r| {
        r.s()?;
        r.skip(13)?;
        r.s()?;
        r.skip(12)
    })?;
    // 26636972: autoTargetingConstraintDataList and gimmickConstraintDataList,
    // two optional lists (parsed +0x1F8, +0x200) absent on all 14218 records;
    // their element reader is not decoded, so a present one fails the record
    // (`gimmick_tail.constraint_list`).
    for field in ["autoTargetingConstraintDataList", "gimmickConstraintDataList"] {
        if r.opt()? {
            return Err(format!("present: {field}"));
        }
    }
    if r.opt()? {
        faction_structure(&mut r)?; // +0x208 (+0x1F8 through 26480954)
    }
    // The parsed offsets below are 26480954's; every one is +0x10 on 26636972.
    let mut product_dropset = None;
    if r.opt()? {
        // +0x200 productData: list (u32, i64), u32, i64, i64, dropset, u32.
        let n = r.n()?;
        r.skip(12 * n)?;
        r.skip(4 + 8 + 8)?;
        product_dropset = Some(r.u32()?);
        r.skip(4)?;
    }
    r.oeach(|r| r.s().map(|_| ()))?; // +0x208 housingHideTargetAliasNameListOnFocus
    if r.opt()? {
        r.skip(4 * 3 + 2)?; // +0x210 gamePlayObjectShareData
    }
    if r.opt()? {
        // +0x218 craftToolData: u16, list u16, u8.
        r.skip(2)?;
        let n = r.n()?;
        r.skip(2 * n + 1)?;
    }
    r.skip(4)?; // +0x220 jammedLogoutEffectName
    r.oeach(|r| r.skip(8))?; // +0x228 managementStatDataList
    if r.opt()? {
        r.s()?; // +0x230 gimmickClockData
        r.s()?;
    }
    // +0x238 gimmickStatusOverrideList: (status, u8 present + 40 bytes, u8).
    r.oeach(|r| {
        r.skip(4)?;
        if r.opt()? {
            r.skip(40)?;
        }
        r.skip(1)
    })?;
    // +0x240 .. +0x268: gimmickNameHash, timerRandomInterval (u64),
    // generateEffectData (u32, u8, u8), six u32.
    r.skip(4 + 8 + 6 + 4 * 6)?;
    r.s()?; // +0x26C dropOffsetSocketName
    r.skip(4 * 11 + 4 * 2 + 4 * 9)?; // +0x270 .. +0x2C4
    r.skip(4)?; // +0x2C8 gimmickGroupInfo
    let breakable = r.u16()?; // +0x2CA breakableObjectInfo
    // +0x2CC .. +0x2E6: six u32, three u16, (u16, u16, u8), two u32.
    r.skip(4 * 6 + 2 * 3 + 5 + 4 * 2)?;
    // +0x2E8 .. +0x345: two u8, the 92-byte run; then two u8 26949954 added
    // in front of respawnTimeSeconds, syncChannelWithPlayer and
    // isAttackThrowable (parsed +0x356/+0x357 on 26949954, in what was
    // padding, so respawnTimeSeconds did not move).
    // 27311695 removed isHousingGimmick from the flag run.
    r.skip(2 + 91 + 2)?;
    r.skip(8)?; // +0x348 respawnTimeSeconds
    let n = r.n()?;
    r.skip(8 * n)?; // +0x350 elementalMaterialInfoList
    r.oeach(|r| r.skip(8))?; // +0x360 elementalStatusInitialStatList
    if r.opt()? {
        // +0x368 customVolumeGroupDataList: three lists of (u8 present +
        // (u32, string, 40 bytes)).
        for _ in 0..3 {
            r.each(|r| {
                if r.opt()? {
                    r.skip(4)?;
                    r.s()?;
                    r.skip(V40)?;
                }
                Ok(())
            })?;
        }
    }
    if r.opt()? {
        // +0x370 defaultSpawnReasonData: u32, u64, list (u64, u32).
        r.skip(12)?;
        let n = r.n()?;
        r.skip(12 * n)?;
    }
    r.skip(4 * 4 + 5)?; // +0x378 .. +0x38A
    if !r.at_end() {
        return Err(format!("the walk ends at {} of a {}-byte record", r.o, rec.len()));
    }
    Ok(Full { head, dropsets, drop_items, product_dropset, breakable })
}

/// `interactioninfo`'s 24 one-byte head fields (`gimmick_tail.py`
/// `INTER_FLAGS`): `checkLootableField` is the sixth.
pub const CHECK_LOOTABLE_FIELD: usize = 5;
pub const INTER_FLAG_BYTES: usize = 24;

/// The head of an `interactioninfo` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interaction {
    pub name: String,
    /// `checkLootableField`.
    pub lootable: bool,
    /// `rewardDropSetInfo` (0 = none).
    pub reward_dropset: u32,
}

/// An `interactioninfo` record's head: its prefix (`u32 key, u32 index` on
/// 26949954, `u32 name_len, name, u32 key` through 26636972), the 24 flag
/// bytes, `u32 rewardDropSetInfo`. `checkLootableField` must be 0 or 1 and the
/// key must repeat the header's. The name is the record's own when it carries
/// one (it must be printable ASCII), else `header_name`, the one the table's
/// header gives it.
pub fn interaction_head(rec: &[u8], key: u32, index: usize, header_name: &str) -> Result<Interaction, Stop> {
    let (own, mut r) = fields(rec, key, index)?;
    let name = match own {
        Some(n) if !n.bytes().all(|c| (0x20..=0x7E).contains(&c)) => return Err("the name is not printable ASCII".into()),
        Some(n) => n,
        None => header_name.to_string(),
    };
    let flags = r.take(INTER_FLAG_BYTES)?;
    let reward_dropset = r.u32()?;
    let lootable = match flags.get(CHECK_LOOTABLE_FIELD) {
        Some(0) => false,
        Some(1) => true,
        Some(b) => return Err(format!("checkLootableField reads {b}, not a bool")),
        None => return Err("no checkLootableField".into()),
    };
    Ok(Interaction { name, lootable, reward_dropset })
}

/// An `interactioninfo` record's name and `checkLootableField`; see
/// [`interaction_head`].
pub fn interaction(rec: &[u8], key: u32, index: usize, header_name: &str) -> Result<(String, bool), Stop> {
    interaction_head(rec, key, index, header_name).map(|i| (i.name, i.lootable))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn le(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    fn s(out: &mut Vec<u8>, t: &[u8]) {
        out.extend_from_slice(&le(t.len() as u32));
        out.extend_from_slice(t);
    }

    fn ls(out: &mut Vec<u8>, key: u64) {
        out.push(0);
        out.extend_from_slice(&key.to_le_bytes());
        s(out, b"0");
    }

    /// One override naming `interaction`, with one condition whose tree is
    /// `and(CheckGimmickState, not(IsCrimeTarget))`.
    fn override_bytes(interaction: u32) -> Vec<u8> {
        let mut o = le(interaction).to_vec();
        ls(&mut o, 7);
        o.extend_from_slice(&le(0));
        o.extend_from_slice(&le(0)); // (string, u32) list
        o.extend_from_slice(&le(0)); // (4 strings, 36) list
        o.extend_from_slice(&le(1)); // one condition
        o.extend_from_slice(&[1, 1, 1]); // present, present, and
        o.extend_from_slice(&[3]);
        o.extend_from_slice(&0x067u16.to_le_bytes());
        o.extend_from_slice(&le(42));
        o.push(0); // no +0x98
        o.extend_from_slice(&[2, 3]);
        o.extend_from_slice(&0x106u16.to_le_bytes()); // IsCrimeTarget, 0x104 before 26636972
        o.push(1); // a +0x98: string, 11 bytes
        s(&mut o, b"x");
        o.extend_from_slice(&[0; 11]);
        o.extend_from_slice(&[0; 3]); // opt_cond tail
        o.push(0); // second opt_cond absent
        o.extend_from_slice(&[0; 11]);
        o.extend_from_slice(&le(0)); // 28-byte list
        o.extend_from_slice(&le(0)); // key list
        o.extend_from_slice(&le(0)); // dropset (the dialogset u32 before it left in 26949954)
        o.extend_from_slice(&[0; 5]);
        o
    }

    /// A `KeyOnly` record (26949954): key, index 0, then the fields.
    fn record(key: u32, interaction: u32, tags: &[&str], name_key: u64) -> Vec<u8> {
        let mut r = Vec::new();
        r.extend_from_slice(&le(key));
        r.extend_from_slice(&le(0));
        r.push(0);
        s(&mut r, b"path");
        r.push(1);
        r.extend_from_slice(&le(1));
        r.push(1);
        r.extend_from_slice(&override_bytes(interaction));
        r.extend_from_slice(&le(0)); // propertyList
        ls(&mut r, name_key);
        s(&mut r, b"");
        r.extend_from_slice(&[0; 8]);
        r.push(0); // remoteCatchable
        r.push(0); // chartParameters
        r.push(1);
        r.extend_from_slice(&le(tags.len() as u32));
        for t in tags {
            s(&mut r, t.as_bytes());
        }
        r.push(0); // triggerVolumeGroupDataList absent
        r
    }

    #[test]
    fn the_walk_reads_overrides_and_tags() {
        let r = record(1005717, 10028, &["catch_itemcontainer", "x"], (1005717u64 << 32) | 0x200);
        let g = gimmick(&r, 1005717, 0).unwrap();
        assert_eq!(g.interactions, vec![10028]);
        assert_eq!(g.tags, vec!["catch_itemcontainer".to_string(), "x".to_string()]);
    }

    #[test]
    fn a_misaligned_walk_is_refused() {
        // The gimmickName key of another record.
        let r = record(1005717, 10028, &[], (1005718u64 << 32) | 0x200);
        assert!(gimmick(&r, 1005717, 0).is_err());
        // The header's key differs.
        let r = record(1005717, 10028, &[], (1005717u64 << 32) | 0x200);
        assert!(gimmick(&r, 1005718, 0).is_err());
        // Truncated.
        assert!(gimmick(&r[..r.len() - 1], 1005717, 0).is_err());
        // A present byte that is not a bool.
        let mut bad = r.clone();
        let last = bad.len() - 1;
        bad[last] = 2;
        assert!(gimmick(&bad, 1005717, 0).is_err());
    }

    #[test]
    fn an_unknown_condition_subtype_is_refused() {
        let mut r = Vec::new();
        r.extend_from_slice(&[3]);
        r.extend_from_slice(&0x0FFu16.to_le_bytes());
        assert!(cond_node(&mut R::new(&r, 0), 0).is_err());
        assert!(cond_node(&mut R::new(&[9], 0), 0).is_err());
        // The subtype 26636972 inserted is in no table.
        let mut r = vec![3];
        r.extend_from_slice(&0x090u16.to_le_bytes());
        assert!(cond_node(&mut R::new(&r, 0), 0).is_err());
    }

    #[test]
    fn condition_ids_respect_both_insertions() {
        assert_eq!(cond_subtype(0x66), None);
        assert_eq!(cond_subtype(0x67), Some(0x66));
        assert_eq!(cond_subtype(0x85), Some(0x84));
        assert_eq!(cond_subtype(0x90), Some(0x8F));
        assert_eq!(cond_subtype(0x91), None);
        assert_eq!(cond_subtype(0xA0), Some(0x9E));
        assert_eq!(cond_subtype(0x110), Some(0x10E));
        assert_eq!(cond_subtype(0x16D), Some(0x16B));
    }

    /// A 26949954 drop entry: i64, kind 0, three conditions (`cond` as the
    /// second, the others absent), u32 tag, weight, i64, min, max, u16
    /// enchantLevel, u32 item.
    fn entry(cond: &[u8]) -> Vec<u8> {
        let mut e = vec![0u8; 8];
        e.push(0);
        e.push(0);
        if cond.is_empty() {
            e.push(0);
        } else {
            e.extend_from_slice(cond);
        }
        e.push(0);
        e.extend_from_slice(&[0; 4]);
        for v in [100i64, 0, 2, 5] {
            e.extend_from_slice(&v.to_le_bytes());
        }
        e.extend_from_slice(&[0xFF, 0xFF]);
        e.extend_from_slice(&le(22008));
        e
    }

    #[test]
    fn a_drop_entry_reads_its_conditions_inline() {
        for cond in [
            &[][..],
            // CompleteQuest(1000017): present, present, leaf 0x46, u32, no
            // +0x98, three tail bytes.
            &[1, 1, 3, 0x46, 0, 0x11, 0x42, 0x0F, 0, 0, 0, 0, 1][..],
            // A Key leaf (QuestKey, key type 18: a u32), no +0x98; 0x120 on
            // disk is KEY_LEAF in the table's numbering.
            &[1, 1, 3, 0x20, 0x01, 18, 6, 0x4B, 0x43, 0x0F, 0, 0, 0, 0][..],
        ] {
            let e = entry(cond);
            let mut r = R::new(&e, 0);
            let d = drop_entry(&mut r).unwrap();
            assert_eq!((d.kind, d.weight, d.min, d.max), (DROP_KIND_ITEM, 100, 2, 5));
            assert_eq!(r.o, e.len(), "the walk ends on the entry's last byte");
        }
        // A condition subtype no table has fails the entry.
        let e = entry(&[1, 1, 3, 0xFF, 0x0F, 0, 0, 0]);
        assert!(drop_entry(&mut R::new(&e, 0)).is_err());
    }

    #[test]
    fn the_key_leaf_width_follows_its_key_type() {
        assert_eq!(key_leaf_width(28), Some(2)); // RegionKey, a u16
        assert_eq!(key_leaf_width(16), Some(8)); // SubMissionKey, two u32
        assert_eq!(key_leaf_width(29), Some(0)); // EnterRegion()
        assert_eq!(key_leaf_width(200), None);
    }

    #[test]
    fn the_interaction_head_reads_the_loot_flag() {
        let mut r = Vec::new();
        r.extend_from_slice(&le(5));
        r.extend_from_slice(&le(0));
        let mut flags = [0u8; INTER_FLAG_BYTES];
        flags[CHECK_LOOTABLE_FIELD] = 1;
        r.extend_from_slice(&flags);
        r.extend_from_slice(&le(0));
        assert_eq!(interaction(&r, 5, 0, "Gimmick_PickUp"), Ok(("Gimmick_PickUp".to_string(), true)));
        assert!(interaction(&r, 6, 0, "").is_err());
        let mut bad = r.clone();
        bad[8 + CHECK_LOOTABLE_FIELD] = 2;
        assert!(interaction(&bad, 5, 0, "").is_err());
    }
}
