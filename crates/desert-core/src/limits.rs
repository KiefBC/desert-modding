//! Per-item auto-loot limits keyed by stable item keys. Only the menu needs
//! the cached bag counts. Pickup decisions must use a fresh inventory read.

use crate::{ini, live::LiveConfig};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const MAX_LIMIT: u32 = 999_999_999;
const FILE: &str = "DesertTooling.limits";
type Rules = BTreeMap<u32, u32>;
type Counts = BTreeMap<u32, u64>;

static PATH: OnceLock<PathBuf> = OnceLock::new();
static RULES: LiveConfig<Arc<Rules>> = LiveConfig::new();
static EDIT: Mutex<()> = Mutex::new(());

/// Load once on the Harvest worker after installing the startup hooks.
/// A missing file means unlimited. Only an explicit edit creates the file.
pub fn init(dir: &Path) {
    PATH.get_or_init(|| {
        let path = dir.join(FILE);
        match read(&path) {
            Ok(next) => RULES.publish(&Arc::new(next)),
            Err(e) => crate::log!("[limits] {e}"),
        }
        path
    });
}

pub fn rules() -> Arc<Rules> {
    RULES.load()
}

/// Game callbacks must skip the pickup if a new set is being published.
pub fn try_rules() -> Option<Arc<Rules>> {
    RULES.try_load()
}

/// Sum all stacks of this item into `held` before calling.
pub fn remaining(limit: u32, held: u64) -> u32 {
    limit.saturating_sub(u32::try_from(held).unwrap_or(u32::MAX))
}

fn parse(text: &str) -> Rules {
    // An item can disappear from the current catalogue after an update.
    // Keep its preference, including an explicit zero, across other edits.
    ini::lines(text.trim_start_matches('\u{feff}'))
        .filter_map(|line| {
            let ini::Line::Pair(key, value) = line else { return None };
            let item = key.parse::<u32>().ok()?;
            let limit = value.parse::<u32>().ok()?;
            (item != 0 && limit <= MAX_LIMIT).then_some((item, limit))
        })
        .collect()
}

fn read(path: &Path) -> Result<Rules, String> {
    match ini::read_stable(path) {
        Ok((_, text)) => Ok(parse(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Rules::new()),
        Err(e) => Err(format!("Cannot read {FILE}: {e}")),
    }
}

fn save(path: &Path, rules: &Rules) -> Result<(), String> {
    let mut text = String::from("# Auto-loot item key = bag limit. 0 skips this item. Remove for unlimited.\n");
    text.extend(rules.iter().map(|(item, limit)| format!("{item}={limit}\n")));
    ini::write_atomically(path, &text).map_err(|e| format!("Cannot save {FILE}: {e}"))
}

/// Explicit menu action. Serialize editors independently of the snapshot
/// lock so a slow or failed write leaves game callbacks on the old rules.
/// `None` removes the rule and `Some(0)` stops automatic pickups of the item.
pub fn set_limit(item: u32, limit: Option<u32>) -> Result<(), String> {
    if item == 0 || limit.is_some_and(|n| n > MAX_LIMIT) {
        return Err("Invalid item or limit".into());
    }
    let _edit = EDIT.try_lock().map_err(|_| "Another item limit is being saved")?;
    let path = PATH.get();
    let mut next = match path {
        // Preserve edits made on disk since startup. An unreadable file
        // must never be replaced by a single new rule.
        Some(path) => read(path)?,
        None if cfg!(windows) => return Err("Item limits are still loading".into()),
        None => (*rules()).clone(), // Native menu preview has no game directory.
    };
    let old = match limit {
        Some(n) => next.insert(item, n),
        None => next.remove(&item),
    };
    if let Some(path) = path.filter(|_| old != limit) {
        save(path, &next)?;
    }
    RULES.publish(&Arc::new(next));
    Ok(())
}

const FRESH: Duration = Duration::from_secs(2);

struct Inventory {
    viewed: Option<Instant>,
    snapshot: Option<(Instant, Arc<Counts>)>,
}

static BAG: Mutex<Inventory> = Mutex::new(Inventory { viewed: None, snapshot: None });

/// Request a refresh while the page is open. An absent key in a valid
/// snapshot means zero. A missing snapshot means the bag is unavailable.
pub fn counts() -> Option<Arc<Counts>> {
    let mut bag = BAG.try_lock().ok()?;
    bag.viewed = Some(Instant::now());
    let (at, snapshot) = bag.snapshot.as_ref()?;
    (at.elapsed() < FRESH).then(|| Arc::clone(snapshot))
}

pub fn counts_requested() -> bool {
    BAG.try_lock().is_ok_and(|bag| bag.viewed.is_some_and(|at| at.elapsed() < FRESH))
}

/// Worker only. Publish `None` immediately when the world or bag vanishes.
pub fn publish_counts(next: Option<Counts>) {
    let snapshot = next.map(|map| (Instant::now(), Arc::new(map)));
    BAG.lock().unwrap_or_else(|e| e.into_inner()).snapshot = snapshot;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowance_resumes_below_the_limit_and_never_wraps() {
        assert_eq!(remaining(100, 99), 1);
        assert_eq!(remaining(50, 49), 1);
        assert_eq!(remaining(100, 100), 0);
        assert_eq!(remaining(100, u64::MAX), 0);
        assert_eq!(remaining(0, 0), 0);
        assert_eq!(remaining(100, 72), 28);
    }

    #[test]
    fn last_valid_entry_wins_and_zero_is_a_limit() {
        let text = "\u{feff}757002=61\r\n757002 = 100\n757002=-1\n757002=1000000000\n\
                    0=10\nno key\n1001198=0\n; comment\n9999999=999999999\n";
        assert_eq!(parse(text), Rules::from([(757002, 100), (1001198, 0), (9999999, MAX_LIMIT)]));
    }

    #[test]
    fn edits_are_atomic_and_keep_unlisted_items() {
        let dir = std::env::temp_dir().join(format!("desert-core-limits-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        init(&dir);
        set_limit(757002, None).unwrap();
        assert!(!path.exists());
        assert!(set_limit(0, Some(5)).is_err());
        assert!(set_limit(757002, Some(MAX_LIMIT + 1)).is_err());
        set_limit(757002, Some(100)).unwrap();
        let previous = rules();
        std::fs::write(&path, "757002=100\n4294967295=0\n").unwrap();
        set_limit(757002, None).unwrap();
        let expected = Rules::from([(u32::MAX, 0)]);
        assert_eq!(*previous, Rules::from([(757002, 100)]));
        assert_eq!(read(&path).unwrap(), expected);
        assert_eq!(*try_rules().unwrap(), expected);
        std::fs::create_dir(ini::temp_path(&path)).unwrap();
        assert!(set_limit(757002, Some(70)).is_err());
        assert_eq!(read(&path).unwrap(), expected);
        assert_eq!(*rules(), expected);
        std::fs::remove_dir(ini::temp_path(&path)).unwrap();
        set_limit(u32::MAX, None).unwrap();
        assert!(read(&path).unwrap().is_empty());
        std::fs::write(&path, [0xff]).unwrap();
        assert!(set_limit(757002, Some(70)).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), [0xff]);
        assert!(rules().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn menu_requests_expire_and_missing_bag_is_distinct_from_empty() {
        assert!(!counts_requested());
        assert_eq!(counts(), None);
        assert!(counts_requested());
        publish_counts(Some(Counts::new()));
        assert!(counts().unwrap().is_empty());
        {
            let mut bag = BAG.lock().unwrap();
            let stale = Instant::now() - FRESH;
            bag.viewed = Some(stale);
            bag.snapshot.as_mut().unwrap().0 = stale;
        }
        assert!(!counts_requested());
        assert_eq!(counts(), None);
        publish_counts(Some(Counts::from([(757002, 88)])));
        assert_eq!(counts().unwrap().get(&757002), Some(&88));
        publish_counts(None);
        assert_eq!(counts(), None);
    }
}
