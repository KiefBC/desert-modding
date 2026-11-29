//! `[Harvest] DumpTable=1`: the decision to copy the gimmickinfo table body
//! out of the loader's stream buffer, and the name of the file it lands in.
//!
//! A diagnostic: the bytes the game actually loaded, to compare against what
//! the offline tools in `crates/tools/` read out of the game's archives (they
//! no longer read this file). Through 26636972 the game parked the whole
//! table body in the record loader's stream buffer while it loaded the table,
//! so the plugin took its own copy there, once per session, and wrote it
//! beside the log. The 0.17.0 re-target took a 26949954 stream to hold one
//! record at a time, always, so a one-record stream is refused
//! ([`ONE_RECORD`]) and the game's own archive (`just extract-tables`) is
//! the copy to read then. Both launches of 2026-11-29 showed the boot pass
//! still hands the loader the whole table body, so the hook's first call
//! there is a whole-table stream and, with `DryRun=1`, [`dump_decision`]
//! says `Take` as it did through 26636972: the dump should work again at
//! boot. **Not tried in game on this build**, which is what the startup
//! `[ini]` line and the setting's help text say.
//!
//! The copy happens in `hook.rs`, on a game thread, because the buffer is
//! freed a couple of seconds after the last load; the write happens in
//! `entry.rs`, on the plugin's own thread, because file IO does not belong on a
//! game thread. What is here is the part between the two that can be wrong
//! without the game being involved at all - whether to take the copy - and it
//! lives in its own module rather than in `hook.rs` because that whole module
//! is `#[cfg(windows)]` (it reads game memory), and this has to be testable on
//! the native Linux target like the rest of the pure logic.

/// What the dump is written as, beside `DesertTooling.log` in `bin64`. Named
/// in the ini's help text and in the docs, so it does not move.
pub const FILE_NAME: &str = "DesertTooling.gimmickinfo.bin";

/// The largest stream size a dump is taken for.
///
/// The body is ~22 MB today (`size=0x1562667` on the build this was written
/// against). A size beyond this means the layout model is wrong - `+0x18` is
/// not the size any more - not that the table grew tenfold, and allocating
/// whatever a misread field says on a game thread is how a diagnostic turns
/// into an out-of-memory abort.
pub const MAX_DUMP: usize = 256 << 20;

/// What the hook's first call does about the dump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DumpDecision {
    /// `DumpTable=0`: nothing to do, and nothing to say.
    Skip,
    /// `DumpTable=1`, but the copy would not be trustworthy or the stream does
    /// not look like the one the layout model describes. The text is the
    /// log line's body after `[dump] `; the preceding `[gimmick] first call:`
    /// line carries the raw size, so it is not repeated here.
    Refuse(&'static str),
    /// Copy `size` bytes from the stream buffer.
    Take,
}

/// What the refusal says when the stream holds one record, not the table.
pub const ONE_RECORD: &str = "table NOT dumped: the loader's first stream held one record, not the table body (a \
     reload, not the boot pass); read the game's own archive instead (`just extract-tables`)";

/// Decide whether the hook's first call copies the table body.
///
/// The `DryRun` requirement is what makes the copy vanilla. Several game
/// threads can be inside the hook at once for different records, and each one
/// that multiplies writes into this same buffer, so without `DryRun` some of
/// the records the copy reads could already be multiplied - and nothing in the
/// bytes would say which. Under `DryRun=1` the hook writes nothing at all, so
/// every byte in the buffer is the one the game read off disk.
///
/// `DryRun` is checked before the size so that a player who set only
/// `DumpTable=1` is told the thing they can fix, not a layout complaint that
/// might never have come up.
/// `whole_table` is whether the stream holds the table body at all, which the
/// hook decides from the size: a stream whose size is the record's own entry
/// size is one record (a lazy load); the boot pass's streams are the table
/// body.
pub fn dump_decision(dump_table: bool, dry_run: bool, size: usize, whole_table: bool) -> DumpDecision {
    if !dump_table {
        return DumpDecision::Skip;
    }
    if !whole_table {
        return DumpDecision::Refuse(ONE_RECORD);
    }
    if !dry_run {
        return DumpDecision::Refuse("DumpTable=1 ignored: needs DryRun=1 so the copy is vanilla");
    }
    if size == 0 {
        return DumpDecision::Refuse(
            "table NOT dumped: the stream reports a size of 0, so the stream layout does not hold \
             on this build",
        );
    }
    if size > MAX_DUMP {
        return DumpDecision::Refuse(
            "table NOT dumped: the stream reports a size over 256 MiB against ~22 MB expected, so \
             the stream layout does not hold on this build",
        );
    }
    DumpDecision::Take
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The default: whatever else is true, `DumpTable=0` never copies and
    /// never logs - not even for a size that would be refused.
    #[test]
    fn dump_table_off_is_skip_whatever_else_holds() {
        for dry in [false, true] {
            for size in [0, 1, 0x1562667, MAX_DUMP + 1, usize::MAX] {
                assert_eq!(dump_decision(false, dry, size, true), DumpDecision::Skip, "{dry} {size:#x}");
            }
        }
    }

    /// Without `DryRun` the copy could hold multiplied records, so it is
    /// refused - and it says so in the words the startup line uses, before any
    /// size complaint.
    #[test]
    fn without_dry_run_it_is_refused_before_the_size_is_looked_at() {
        for size in [0, 0x1562667, usize::MAX] {
            match dump_decision(true, false, size, true) {
                DumpDecision::Refuse(why) => {
                    assert!(why.contains("needs DryRun=1"), "{why}");
                    assert!(why.starts_with("DumpTable=1 ignored"), "{why}");
                }
                other => panic!("{size:#x}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_zero_size_is_refused() {
        match dump_decision(true, true, 0, true) {
            DumpDecision::Refuse(why) => assert!(why.contains("size of 0"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    /// The cap is inclusive: exactly `MAX_DUMP` is taken, one byte more is not.
    #[test]
    fn a_size_past_the_cap_is_refused_and_the_cap_itself_is_taken() {
        assert_eq!(dump_decision(true, true, MAX_DUMP, true), DumpDecision::Take);
        for size in [MAX_DUMP + 1, u32::MAX as usize, usize::MAX] {
            match dump_decision(true, true, size, true) {
                DumpDecision::Refuse(why) => assert!(why.contains("256 MiB"), "{size:#x}: {why}"),
                other => panic!("{size:#x}: {other:?}"),
            }
        }
    }

    /// The real table, as the log reported it on 2026-09-24, and the smallest
    /// body there could be.
    #[test]
    fn a_plausible_size_under_dry_run_is_taken() {
        assert_eq!(dump_decision(true, true, 0x1562667, true), DumpDecision::Take);
        assert_eq!(dump_decision(true, true, 1, true), DumpDecision::Take);
    }

    /// Every refusal is a line of its own in the log, so none may be empty or
    /// carry the prefix the caller adds.
    #[test]
    fn refusal_texts_are_log_ready() {
        for (dry, size) in [(false, 1), (true, 0), (true, MAX_DUMP + 1)] {
            let DumpDecision::Refuse(why) = dump_decision(true, dry, size, true) else {
                panic!("{dry} {size:#x} should be refused");
            };
            assert!(!why.is_empty());
            assert!(!why.starts_with("[dump]"), "{why}");
        }
    }

    /// A one-record stream (26949954) is refused whatever else holds, before
    /// the `DryRun` complaint, and `DumpTable=0` still says nothing.
    #[test]
    fn a_one_record_stream_is_refused_and_says_why() {
        for dry in [false, true] {
            for size in [0, 0x2F5, MAX_DUMP + 1] {
                assert_eq!(dump_decision(true, dry, size, false), DumpDecision::Refuse(ONE_RECORD));
                assert_eq!(dump_decision(false, dry, size, false), DumpDecision::Skip);
            }
        }
        assert!(ONE_RECORD.contains("one record") && ONE_RECORD.contains("extract-tables"));
    }

    #[test]
    fn the_file_name_is_the_one_the_help_names() {
        assert_eq!(FILE_NAME, "DesertTooling.gimmickinfo.bin");
    }
}
