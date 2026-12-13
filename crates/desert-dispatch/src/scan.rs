//! The dispatch subsystem's thread: resolve the tables by content, install
//! the two record-loader hooks, then, for the life of the process, follow the
//! ini, re-apply a changed lever to the records loaded right now, and print
//! the census of what the hooks have seen.
//!
//! **Nothing in this file writes to the game.** The load-time writes are
//! [`crate::hook`]'s, the live-path writes [`crate::apply`]'s; this file
//! decides when a live pass runs and hands it the levers. The census below
//! reads [`crate::remember`], which the hooks fill as records load: it is
//! cumulative over everything loaded so far, it is the disk's vanilla
//! whatever the levers say, and nothing here reads a parsed object.
//!
//! Startup order matters because the loaders are called throughout a session
//! since 26949954: the hooks go in as soon as the accessor scan has resolved
//! them, before anything else this thread does (the `[banking]` signature
//! walk, every slot line).
//!
//! Every census line counts against one per-tick budget, the `MaxLines` the
//! ini sets, and a mission or a row is printed once: the log is one file
//! shared with the looter and the gatherer's hook, and every write takes the
//! process-wide lock.
//!
//! Three clocks share the one loop: the ini is stat'd every
//! [`RELOAD_POLL_MS`]; the census and the live pass's second run happen every
//! [`WATCH_MS`]; the hook counters are printed at most every
//! [`STAT_SECS`], and only when they moved.

use crate::census;
use crate::config::{self, Config, Levers};
use crate::hook::{self, Table};
use crate::module::MainModule;
use crate::node::{self, Cond, DropsetEntry, DropsetRow, Operation, RewardSummary, Summary};
use crate::remember::{self, RowKind};
use crate::{apply, gimmick, log, safe};

/// How many distinct condition subtypes the histogram line names before it
/// summarises the tail. Every subtype is still counted.
const HISTOGRAM_KEYS: usize = 250;
/// How often the census looks for missions and rows the hooks have
/// remembered since the last look.
const WATCH_MS: u64 = 2000;
/// How many polls a count must hold still before a census settles; the buff
/// census (`census.rs`) uses the same constant.
pub(crate) const STABLE_POLLS: u32 = 2;
/// How often `DesertTooling.ini` is stat'd for a change: the one-second
/// budget every subsystem gives the overlay's write.
const RELOAD_POLL_MS: u64 = 1000;
/// Seconds between two `[hook] stat` lines, and only when a counter moved:
/// records reload on every eviction, so the counters never settle.
const STAT_SECS: u64 = 60;

/// Read the `[Dispatch]` section, or the defaults if there is nothing to read.
fn load_config(path: &std::path::Path) -> Config {
    match desert_core::ini::read_stable(path) {
        Ok((_, text)) => {
            let (cfg, warnings) = config::parse(&text);
            for w in warnings {
                crate::log!("[ini] {w}");
            }
            cfg
        }
        Err(_) => {
            crate::log!("[ini] {} not found, using defaults", path.display());
            Config::default()
        }
    }
}

/// The per-pass ceiling on log lines that `MaxLines` sets, and the one place
/// that ceiling is enforced. **Every** census line goes through
/// [`Budget::take`]: mission lines, reward row and entry lines, raw lines.
pub(crate) struct Budget {
    used: u32,
    max: u32,
    /// Set the first time a line was refused, so the `[cap]` line is written
    /// only when the cap bit.
    capped: bool,
}

impl Budget {
    pub(crate) fn new(max: u32) -> Self {
        Budget { used: 0, max, capped: false }
    }

    /// True once a line has been refused.
    pub(crate) fn capped(&self) -> bool {
        self.capped
    }

    /// How many lines this pass has claimed.
    pub(crate) fn used(&self) -> u32 {
        self.used
    }

    /// Claim one line, or refuse it and remember that the cap bit.
    pub(crate) fn take(&mut self) -> bool {
        if self.used < self.max {
            self.used += 1;
            true
        } else {
            self.capped = true;
            false
        }
    }
}

fn ini_summary(cfg: &Config) -> String {
    format!(
        "Enabled={} LogRecords={} MaxLines={} Debug={} DumpRaw={} DumpRewards={} \
         DumpBuffs={} Speed={} Rewards={} NoSkillRequirement={} \
         AnyOperatorCount={} MaterialReduction={} DryRun={}",
        cfg.enabled as u8,
        cfg.log_records as u8,
        cfg.max_lines,
        cfg.debug as u8,
        cfg.dump_raw as u8,
        cfg.dump_rewards as u8,
        cfg.dump_buffs as u8,
        cfg.speed,
        cfg.rewards,
        cfg.no_skill_requirement as u8,
        cfg.any_operator_count as u8,
        cfg.material_reduction,
        cfg.dry_run as u8
    )
}

/// Keep the last stable revision while the file is missing or unreadable.
fn ini_mtime(path: &std::path::Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// A manager slot by content, logged either way.
fn slot_of(module: &crate::module::ScanImage, sites: &gimmick::AccessorSites, table: &[u8], what: &str) -> Option<usize> {
    match sites.manager_slot(module.bytes(), table) {
        Ok(rva) => {
            crate::log!(
                "{} manager slot at +0x{rva:X} (0x{:X})",
                String::from_utf8_lossy(table),
                module.base + rva
            );
            Some(module.base + rva)
        }
        Err(e) => {
            crate::log!("the {} manager slot was NOT found: {e}; {what}", String::from_utf8_lossy(table));
            None
        }
    }
}

/// Install the hooks, then watch for the life of the process. **Does not
/// return** unless the module or the accessor template will not resolve.
///
/// `[Dispatch] Enabled=0` does not stop this: the hooks are installed
/// whatever it says (an inline hook can only be installed safely before the
/// loaders are in use) and return at once while it is 0, and this loop keeps
/// following the ini, so turning it on mid-session takes effect for every
/// record loaded afterwards.
pub fn start(module: crate::module::ScanImage) {
    let ini_name = config::schema().ini;
    let ini_path = log::exe_dir().join(&ini_name);
    crate::log!("started ({}), settings from [{}] of {ini_name}", crate::VERSION, config::INI_SECTION);
    let cfg = load_config(&ini_path);
    crate::log!("[ini] {}", ini_summary(&cfg));
    // Before the hooks go in: they read their levers from here.
    config::LIVE.publish(&cfg);
    // One accessor scan for every table (with the image base: `FactionNode`
    // is named through a pointer cell). The hooks go in right after it.
    let sites = match module.all_accessors() {
        Ok(s) => s,
        Err(e) => {
            crate::log!("the accessor template could not be scanned: {e}; no hook, nothing to do");
            return;
        }
    };
    let fn_hooked = hook::install_loader(&module, sites, Table::FactionNode);
    let ds_hooked = hook::install_loader(&module, sites, Table::Dropset);
    crate::log!(
        "the loader hooks patch {} as the game loads them; the game re-reads every table from disk \
         every launch, so nothing outlives the plugin",
        match (fn_hooked, ds_hooked) {
            (true, true) => "missions and dropset rows",
            (true, false) => "missions only (the dropsetinfo hook is not installed)",
            (false, true) => "dropset rows only (the FactionNode hook is not installed)",
            (false, false) => "nothing (neither hook is installed)",
        }
    );
    if !cfg.enabled {
        crate::log!(
            "Enabled=0: the hooks are installed and return at once; nothing is read or written until \
             Enabled=1, which takes effect for every record loaded afterwards"
        );
    }
    if cfg.dry_run {
        crate::log!("[ini] DryRun=1: the log shows what would change, nothing is written");
    }

    let fn_slot = slot_of(&module, sites, gimmick::FACTION_NODE_TABLE, "loaded missions are not re-applied live");
    let ds_slot = slot_of(&module, sites, gimmick::DROPSET_TABLE, "loaded dropset rows are not re-applied live");
    let item_slot = slot_of(&module, sites, gimmick::ITEM_TABLE, "material costs can only change on load");
    let skill_slot = slot_of(
        &module,
        sites,
        b"Skill",
        "a cleared skill requirement is put back live only where its index was seen",
    );
    let buff_slot = slot_of(&module, sites, gimmick::BUFF_TABLE, "the buff half of DumpBuffs cannot run");
    let status_slot = slot_of(&module, sites, gimmick::STATUS_TABLE, "the stat half of DumpBuffs cannot run");

    // The two bytes that decide whether anything this subsystem writes can be
    // banked into the save, read once and only read (`node::globals`).
    let (deferred_rva, surplus_rva) = node::globals::resolve_gates(module.bytes());
    for (what, r) in [("deferred-reward", &deferred_rva), ("surplus-worker", &surplus_rva)] {
        if let Err(e) = r {
            crate::log!("[banking] {what} gate: {e}");
        }
    }
    let read = |r: &Result<usize, String>| r.as_ref().ok().and_then(|&rva| safe::read::<u8>(module.base.checked_add(rva)?));
    crate::log!(
        "{}",
        node::globals::banking_gate_line(
            deferred_rva.as_ref().ok().copied(),
            read(&deferred_rva),
            surplus_rva.as_ref().ok().copied(),
            read(&surplus_rva),
        )
    );
    if cfg.dump_buffs {
        crate::log!(
            "[ini] DumpBuffs=1: the buff and stat tables are dumped read-only - only the records the \
             game has loaded at the moment of each pass, since every table is loaded on demand"
        );
    }
    let module = module.into_module();
    watch(cfg, &ini_path, &module, Slots { fn_slot, ds_slot, skill_slot, item_slot }, buff_slot, status_slot);
}

/// The slots the live passes read.
#[derive(Clone, Copy)]
struct Slots {
    fn_slot: Option<usize>,
    ds_slot: Option<usize>,
    skill_slot: Option<usize>,
    item_slot: Option<usize>,
}

/// None leaves the record and its expiry untouched, including during preview.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct LiveKey {
    missions: Option<Levers>,
    materials: Option<u32>,
    rows: apply::RowFactors,
}

fn live_key(cfg: &Config) -> LiveKey {
    let (drops, dry) = cfg.drop_levers(desert_core::drop_levers::load());
    let missions = (!cfg.dry_run).then(|| cfg.levers());
    LiveKey {
        missions,
        materials: missions.map(|m| m.material_reduction),
        rows: apply::RowFactors {
            rewards: missions.map(|m| m.rewards),
            pouches: (!dry).then_some(drops.pouches),
            breakables: (!dry).then_some(drops.breakables),
        },
    }
}

impl LiveKey {
    /// Select only changed groups. Rewards belong exclusively to dropset rows.
    fn changes(self, old: Self) -> Self {
        let mission_fields = |m: Levers| Levers { rewards: 1, material_reduction: 0, ..m };
        Self {
            materials: self.materials.filter(|_| self.materials != old.materials),
            missions: self.missions.filter(|_| self.missions.map(mission_fields) != old.missions.map(mission_fields)),
            rows: apply::RowFactors {
                rewards: self.rows.rewards.filter(|_| self.rows.rewards != old.rows.rewards),
                pouches: self.rows.pouches.filter(|_| self.rows.pouches != old.rows.pouches),
                breakables: self.rows.breakables.filter(|_| self.rows.breakables != old.rows.breakables),
            },
        }
    }

    /// Keep outstanding second passes across rapid edits, always using the
    /// latest values. Switching to preview cancels pending work for that group.
    fn pending(self, changed: Self, previous: Self) -> Self {
        Self {
            materials: changed.materials.or(previous.materials.and(self.materials)),
            missions: changed.missions.or(previous.missions.and(self.missions)),
            rows: apply::RowFactors {
                rewards: changed.rows.rewards.or(previous.rows.rewards.and(self.rows.rewards)),
                pouches: changed.rows.pouches.or(previous.rows.pouches.and(self.rows.pouches)),
                breakables: changed.rows.breakables.or(previous.rows.breakables.and(self.rows.breakables)),
            },
        }
    }
}

fn live_pass(slots: Slots, key: &LiveKey, why: &str) {
    let costs = slots.item_slot.zip(key.materials);
    if let Some(slot) = slots.fn_slot.filter(|_| key.missions.is_some() || costs.is_some()) {
        let o = apply::missions(slot, slots.skill_slot, key.missions.as_ref(), costs);
        if o.records > 0 {
            let settings = key.missions.map(|lev| lev.summary())
                .unwrap_or_else(|| format!("MaterialReduction={}", key.materials.unwrap_or_default()));
            crate::log!("[live] missions ({why}; {settings}): {}", o.summary());
            if let Some(w) = o.warning() {
                crate::log!("[live] WARN missions {w}");
            }
        }
    }
    if let Some(slot) = slots.ds_slot.filter(|_| key.rows != apply::RowFactors::default()) {
        let o = apply::rows(slot, key.rows);
        if o.records > 0 {
            crate::log!("[live] dropset rows ({why}): {}", o.summary());
            if let Some(w) = o.warning() {
                crate::log!("[live] WARN dropset rows {w}");
            }
        }
    }
}

/// When a cumulative summary is due: the count it covers has moved since the
/// last one, and has then held still for [`STABLE_POLLS`] ticks, so a burst
/// of loads is summarised once it has finished rather than once per tick.
#[derive(Default)]
struct Settle {
    last: usize,
    stable: u32,
    said: usize,
    /// Total slots in the last snapshot whose detail lines fully drained.
    printed: usize,
}

impl Settle {
    // Row snapshots include lever rows, but only rewards need to settle.
    fn needs_snapshot(&self, total: usize, other: usize, details: bool) -> bool {
        self.last != self.said || self.last + other != total || (details && self.printed != total)
    }

    fn due(&mut self, n: usize) -> bool {
        if n != self.last {
            self.last = n;
            self.stable = 0;
            return false;
        }
        self.stable = self.stable.saturating_add(1);
        if self.stable < STABLE_POLLS || n == self.said {
            return false;
        }
        self.said = n;
        true
    }
}

/// What the levers do to one remembered mission, for its line: `" levers:
/// dur 160->40 skill 66036->- ops 3->1"` (`would` under `DryRun=1`), or
/// nothing when they leave it alone.
fn lever_suffix(m: &remember::RememberedMission, lev: &Levers, dry: bool) -> String {
    let mut parts = Vec::new();
    if let Some(d) = m.duration {
        let want = lev.duration(d);
        if want != d {
            parts.push(format!("dur {d}->{want}"));
        }
    }
    if lev.clear_skill && m.skill_req != 0 {
        parts.push(format!("skill {}->-", m.skill_req));
    }
    let want = lev.min_operators(m.min_operators);
    if want != m.min_operators {
        parts.push(format!("ops {}->{want}", m.min_operators));
    }
    if parts.is_empty() {
        return String::new();
    }
    format!(" levers{}: {}", if dry { " (dry, would)" } else { "" }, parts.join(" "))
}

/// The census's memory between ticks.
struct Census {
    missions: Settle,
    rewards: Settle,
    row_progress: std::collections::HashMap<u32, usize>,
    levers: usize,
    stats: [hook::Counters; 2],
    rows_edited: (u64, u64, u64),
    last_stat: Option<std::time::Instant>,
}

impl Census {
    fn new() -> Self {
        Census {
            missions: Settle::default(),
            rewards: Settle::default(),
            row_progress: Default::default(),
            levers: 0,
            stats: [hook::Counters::default(); 2],
            rows_edited: (0, 0, 0),
            last_stat: None,
        }
    }

    fn tick(&mut self, cfg: &Config) {
        let mut budget = Budget::new(cfg.max_lines);
        self.missions_tick(cfg, &mut budget, remember::missions());
        self.rows_tick(cfg, &mut budget, remember::rows());
        if cfg.max_lines > 0 && budget.capped() {
            crate::log!(
                "[cap] {} lines this pass (MaxLines={}); the rest print on later passes",
                budget.used(),
                cfg.max_lines
            );
        }
        self.stat_tick(cfg.debug);
    }

    /// One line per mission the first time it is seen (the disk's values,
    /// and what the levers make of them), then the cumulative summary once
    /// the count has settled.
    fn missions_tick<const N: usize>(&mut self, cfg: &Config, budget: &mut Budget, table: &remember::Missions<N>) {
        let count = table.len();
        let details = cfg.log_records && cfg.max_lines > 0;
        if !self.missions.needs_snapshot(count, 0, details) {
            return;
        }
        let mut all = table.snapshot();
        if details && self.missions.printed != all.len() {
            all.sort_by_key(|m| (m.node_idx, m.index));
            let lev = cfg.levers();
            for m in all.iter().filter(|m| !m.logged) {
                if !budget.take() {
                    break;
                }
                crate::log!("{}{}", operation(m).log_line(), lever_suffix(m, &lev, cfg.dry_run));
                table.mark_logged(m.key);
            }
            if !budget.capped() {
                self.missions.printed = all.len();
            }
        }
        if !self.missions.due(all.len()) {
            return;
        }
        let mut sum = Summary::new();
        let mut nodes = std::collections::BTreeSet::new();
        for m in &all {
            if nodes.insert(m.node_idx) {
                sum.record(true);
                sum.record_with_ops();
            }
            sum.operation(&operation(m));
        }
        crate::log!("[census] missions so far: {}", sum.counts_line());
        crate::log!("[census] condition leaves: {}", sum.histogram_line(HISTOGRAM_KEYS));
        crate::log!("[census] skills: {}", sum.skill_line(HISTOGRAM_KEYS));
        crate::log!("[census] rewards: {}", sum.reward_request_line());
        crate::log!("[census] {}", sum.verdict());
    }

    fn rows_tick<const N: usize>(&mut self, cfg: &Config, budget: &mut Budget, table: &remember::Rows<N>) {
        let details = cfg.dump_rewards && cfg.max_lines > 0;
        if !self.rewards.needs_snapshot(table.len(), self.levers, details) {
            return;
        }
        let all = table.snapshot();
        let (rewards, levers): (Vec<_>, Vec<_>) = all.iter().partition(|r| r.kind == RowKind::Reward);
        if details && self.rewards.printed != all.len() {
            for r in rewards.iter().filter(|r| !r.logged) {
                let row = dropset_row(r);
                let start = match self.row_progress.get(&r.key) {
                    Some(&next) => next,
                    None => {
                        if !budget.take() { break; }
                        crate::log!("{}", row.log_line());
                        0
                    }
                };
                let mut next = start;
                for e in row.entries.iter().skip(start) {
                    if !budget.take() { break; }
                    crate::log!("{}", e.log_line(row.row));
                    next += 1;
                }
                if next < row.entries.len() {
                    self.row_progress.insert(r.key, next);
                    break;
                }
                self.row_progress.remove(&r.key);
                table.mark_logged(r.key);
            }
            if !budget.capped() {
                self.rewards.printed = all.len();
            }
        }
        if self.rewards.due(rewards.len()) {
            let requested = desert_core::dropset_table::DISPATCH_REWARD_KEYS.len();
            let mut sum = RewardSummary::new(requested);
            sum.rows_null = requested.saturating_sub(rewards.len());
            for r in &rewards {
                sum.row(&dropset_row(r));
            }
            crate::log!("[rewards] rows so far: {}", sum.counts_line());
            crate::log!("[rewards] {}", sum.verdict());
        }
        if levers.len() != self.levers {
            use desert_core::dropset_table::{RowGroup, ROWS};
            let loaded = |g| levers.iter().filter(|r| r.kind == RowKind::Lever(g)).count();
            let total = |g| ROWS.iter().filter(|r| r.group == g).count();
            crate::log!(
                "dropset levers: pouches {} rows, breakables {} rows loaded so far (of {} and {})",
                loaded(RowGroup::Pouch),
                loaded(RowGroup::Breakable),
                total(RowGroup::Pouch),
                total(RowGroup::Breakable)
            );
            self.levers = levers.len();
        }
    }

    /// The `[hook] stat` lines, when a counter moved and [`STAT_SECS`] have
    /// passed since the last ones (`Debug=1`: on every tick they moved).
    fn stat_tick(&mut self, debug: bool) {
        let recent = self.last_stat.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(STAT_SECS));
        if recent && !debug {
            return;
        }
        let now = [hook::counters(Table::FactionNode), hook::counters(Table::Dropset)];
        let rows = hook::rows_edited();
        if now == self.stats && rows == self.rows_edited {
            return;
        }
        for (t, c) in [(Table::FactionNode, now[0]), (Table::Dropset, now[1])] {
            crate::log!("[hook] stat {}", c.line(t));
        }
        crate::log!(
            "[hook] stat rows edited per lever: Rewards {}, Pouches {}, Breakables {}; remembered {} \
             missions ({} refused), {} rows ({} refused)",
            rows.0,
            rows.1,
            rows.2,
            remember::missions().len(),
            remember::missions().refused(),
            remember::rows().len(),
            remember::rows().refused()
        );
        self.stats = now;
        self.rows_edited = rows;
        self.last_stat = Some(std::time::Instant::now());
    }
}

/// A remembered mission as the census types have it.
fn operation(m: &remember::RememberedMission) -> Operation {
    Operation {
        node_key: m.node_key,
        index: m.index as usize,
        key: m.key,
        group: m.group,
        duration_tenths: m.duration.unwrap_or(0),
        min_operators: m.min_operators,
        max_operators: m.max_operators,
        combat_power: m.combat_power,
        steps: m.steps as usize,
        flag_c0: m.day,
        reward1: m.reward,
        reward2: m.reward_money,
        skill_req: m.skill_req,
        skill_stat: m.skill_stat,
        conds: m.leaves.iter().map(|&subtype| Cond { subtype }).collect(),
    }
}

/// A remembered row as the census types have it. The entries' condition
/// slots print `-`: on disk they are inline trees, not keys.
fn dropset_row(r: &remember::RememberedRow) -> DropsetRow {
    DropsetRow {
        row: r.key,
        draws: i32::try_from(r.draws).unwrap_or(i32::MAX),
        declared_entries: r.declared,
        no_drop_ppm: r.skip_ppm,
        weight_sum: Some(r.total),
        entries: r
            .entries
            .iter()
            .map(|e| DropsetEntry {
                index: e.slot as usize,
                item_row: e.target,
                amount_min: e.min,
                amount_max: e.max,
                weight: e.weight,
                kind: e.kind,
                conds: [node::parsed::dropset::COND_NONE; 3],
            })
            .collect(),
    }
}

/// The loop. Never returns.
fn watch(
    cfg: Config,
    ini_path: &std::path::Path,
    module: &MainModule,
    slots: Slots,
    buff_slot: Option<usize>,
    status_slot: Option<usize>,
) {
    let mut census = Census::new();
    let mut buffs = census::Census::new(buff_slot, status_slot);
    let mut live = cfg;
    let mut last_ini_mtime = None;
    let mut last_watch = std::time::Instant::now();
    let mut drop_generation = 0u32;
    // The levers the loaded records were last brought in line with. At start
    // nothing is loaded through the hooks yet, so there is nothing to bring
    // in line: the hooks apply the startup levers at every load.
    let mut applied = live_key(&live);
    // A changed lever is re-applied twice, one watch interval apart: a record
    // the game loaded with the old levers in the instant between the change
    // and the first pass is caught by the second.
    let mut repeat = LiveKey::default();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(RELOAD_POLL_MS));

        if let Some(snap) = desert_core::drop_levers::load() {
            if snap.generation != drop_generation {
                drop_generation = snap.generation;
                let l = snap.levers;
                crate::log!(
                    "[ini] from [Harvest]: Pouches={} Breakables={} DryRun={}",
                    l.pouches,
                    l.breakables,
                    l.dry_run as u8
                );
            }
        }
        let mtime = ini_mtime(ini_path);
        if mtime != last_ini_mtime {
            if let Ok((stamp, text)) = desert_core::ini::read_stable(ini_path) {
                last_ini_mtime = Some(stamp);
                let (cfg, warnings) = config::parse(&text);
                // A `[Harvest]` or `[Overlay]` edit moves this file too;
                // only a change of this section is a reload.
                if cfg != live {
                    for warning in &warnings {
                        crate::log!("[ini] {warning}");
                    }
                    crate::log!("[ini] reloaded: {}", ini_summary(&cfg));
                    if !cfg.enabled {
                        crate::log!("[ini] Dispatch off. Loaded records revert only outside preview.");
                    }
                    config::LIVE.publish(&cfg);
                    live = cfg;
                }
            }
        }

        let want = live_key(&live);
        let changed = want != applied;
        if !changed && last_watch.elapsed() < std::time::Duration::from_millis(WATCH_MS) {
            continue;
        }
        last_watch = std::time::Instant::now();
        let first = want.changes(applied);
        applied = want;
        if changed {
            repeat = want.pending(first, repeat);
            live_pass(slots, &first, "levers changed");
        } else {
            live_pass(slots, &std::mem::take(&mut repeat), "second pass");
        }
        census.tick(&live);
        if live.dump_buffs {
            buffs.tick(module, &live);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_changes_select_only_affected_records_and_keep_pending_retries() {
        let base = LiveKey {
            missions: Some(Levers::VANILLA),
            materials: Some(0),
            rows: apply::RowFactors { rewards: Some(1), pouches: Some(1), breakables: Some(1) },
        };
        let mut speed = base;
        speed.missions = Some(Levers { speed: 4, ..Levers::VANILLA });
        let first = speed.changes(base);
        assert_eq!(first, LiveKey { missions: speed.missions, ..LiveKey::default() });

        let mut reward = speed;
        reward.missions.as_mut().unwrap().rewards = 3;
        reward.rows.rewards = Some(3);
        let second = reward.changes(speed);
        assert_eq!(second.missions, None);
        assert_eq!(second.rows, apply::RowFactors { rewards: Some(3), ..Default::default() });
        let pending = reward.pending(second, first);
        assert_eq!(pending.missions, reward.missions);
        assert_eq!(pending.rows, second.rows);

        let mut pouch = reward;
        pouch.rows.pouches = Some(5);
        let third = pouch.changes(reward);
        assert_eq!(third.rows, apply::RowFactors { pouches: Some(5), ..Default::default() });
        let mut preview = pouch;
        preview.missions = None;
        preview.rows.rewards = None;
        assert_eq!(preview.pending(preview.changes(pouch), pouch.pending(third, pending)), third);
        assert_eq!(reward.changes(pouch).rows.pouches, Some(1));
        assert_eq!(pouch.changes(pouch), LiveKey::default());
    }

    #[test]
    fn materials_only_schedule_costs_and_preview_cancels_both_passes() {
        let mut cfg = Config::default();
        let base = live_key(&cfg);
        cfg.material_reduction = 50;
        let half = live_key(&cfg);
        let delta = half.changes(base);
        assert_eq!(delta, LiveKey { materials: Some(50), ..LiveKey::default() });
        cfg.dry_run = true;
        let dry = live_key(&cfg);
        assert_eq!(dry.pending(dry.changes(half), delta).materials, None);
        cfg.dry_run = false;
        cfg.enabled = false;
        let off = live_key(&cfg);
        assert_eq!(off.changes(half).materials, Some(0));
        assert_eq!(off.pending(off.changes(half), delta).materials, Some(0));
    }

    #[test]
    fn idle_census_wakes_for_new_keys_and_resumes_capped_details() {
        use desert_core::dispatch_walk::{self, fixture};
        use desert_core::dropset_table::RowGroup;
        crate::log::disable();
        let missions = remember::Missions::<8>::new();
        let rows = remember::Rows::<8>::new();
        let spec = |key| fixture::MissionSpec {
            key, duration: 160, min_operators: 3, skill_req: 66036, reward: 1015055, condition: true,
        };
        let rec = fixture::faction_node(77, 3, &[spec(51), spec(52)]);
        let node = dispatch_walk::faction_node(&rec, 77, 3).unwrap();
        for m in &node.missions {
            assert!(missions.remember(77, 3, 2, m));
        }
        let rec = fixture::dropset(5, 0, &[(true, 0, 600, 2, 5), (true, 6, 400, 100, 500)]);
        let row = dispatch_walk::dropset(&rec, 5, 0).unwrap();
        assert!(rows.remember(5, 0, RowKind::Reward, &row));
        let tick = |c: &mut Census, cfg: &Config| {
            let mut budget = Budget::new(cfg.max_lines);
            c.missions_tick(cfg, &mut budget, &missions);
            c.rows_tick(cfg, &mut budget, &rows);
            budget.used()
        };
        let mut c = Census::new();
        let mut cfg = Config { max_lines: 0, ..Config::default() };
        for _ in 0..=STABLE_POLLS {
            assert_eq!(tick(&mut c, &cfg), 0);
        }
        assert_eq!((c.missions.said, c.rewards.said), (2, 1));
        cfg.max_lines = 1;
        assert_eq!(tick(&mut c, &cfg), 1);
        assert_eq!(tick(&mut c, &cfg), 1);
        assert_eq!(tick(&mut c, &cfg), 1); // row header
        assert_eq!(c.row_progress.get(&5), Some(&0));
        cfg.dump_rewards = false;
        assert_eq!(tick(&mut c, &cfg), 0);
        cfg.dump_rewards = true;
        assert_eq!(tick(&mut c, &cfg), 1);
        assert_eq!(c.row_progress.get(&5), Some(&1));
        assert_eq!(tick(&mut c, &cfg), 1);
        assert!(c.row_progress.is_empty());
        assert_eq!((c.missions.printed, c.rewards.printed), (2, 1));

        let stable = (c.missions.stable, c.rewards.stable);
        for _ in 0..1000 {
            assert!(!c.missions.needs_snapshot(missions.len(), 0, true));
            assert!(!c.rewards.needs_snapshot(rows.len(), c.levers, true));
            assert_eq!(tick(&mut c, &cfg), 0);
        }
        assert_eq!((c.missions.stable, c.rewards.stable), stable);
        assert!(rows.remember(6, 1, RowKind::Lever(RowGroup::Pouch), &row));
        assert_eq!(tick(&mut c, &cfg), 0);
        assert_eq!(c.levers, 1);
        assert!(!c.rewards.needs_snapshot(rows.len(), c.levers, true));
        assert!(rows.remember(7, 2, RowKind::Reward, &row));
        assert_eq!(tick(&mut c, &cfg), 1);
        assert_eq!(c.row_progress.get(&7), Some(&0));
    }

    #[test]
    fn preview_skips_reapplication_including_restore() {
        for enabled in [false, true] {
            let cfg = Config { enabled, dry_run: true, ..Config::default() };
            assert_eq!(live_key(&cfg).missions, None);
        }
        let off = Config { enabled: false, dry_run: false, ..Config::default() };
        assert_eq!(live_key(&off).missions, Some(Levers::VANILLA));
    }
}
