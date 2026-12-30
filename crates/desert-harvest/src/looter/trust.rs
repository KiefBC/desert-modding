//! Nearby NPC Trust. The lookup follows the game's character-key map,
//! then either a shared record or an individual record for this actor.
use super::classification::Vec3;
use desert_core::{manager::plausible, trust::Score};

#[cfg(windows)]
mod live;
mod names;
#[cfg(windows)]
pub(crate) use live::{on_sweep, Worker};

fn definition(key: u32) -> Option<(&'static str, bool)> {
    let index = names::NPCS.binary_search_by_key(&key, |r| r.0).ok()?;
    let &(_, name, unique) = names::NPCS.get(index)?;
    Some((name, unique))
}

fn distance(player: Vec3, npc: Vec3, radius: u8) -> Option<f32> {
    let d = (player.x - npc.x).hypot(player.z - npc.z);
    ((player.y - npc.y).abs() <= 3. && d <= f32::from(radius)).then_some(d)
}

#[derive(Clone, Copy)]
struct Bounds {
    min: i32,
    floor: i32,
    max: i32,
}

impl Bounds {
    fn checked(min: i32, floor: i32, max: i32) -> Option<Self> {
        // A failed or uninitialised config must not widen the slider.
        ((-100..=0).contains(&min) && floor == 0 && (1..=100).contains(&max)).then_some(Self {
            min,
            floor,
            max,
        })
    }
}

/// Getter +1A70310, probe +21A7F60 on 27471360. A successful miss is
/// displayed as a new relationship at zero. Any failed read, inconsistent
/// index or out-of-bounds score leaves the slider unavailable.
fn lookup(
    read: impl Fn(usize, &mut [u8]) -> bool,
    manager: usize,
    key: u32,
    eid: u32,
    unique: bool,
    bounds: Bounds,
) -> Option<Score> {
    if !plausible(manager) {
        return None;
    }
    let word = |a| {
        let mut b = [0; 4];
        read(a, &mut b).then(|| u32::from_le_bytes(b))
    };
    let ptr = |a| {
        let mut b = [0; 8];
        let p = read(a, &mut b).then(|| u64::from_le_bytes(b) as usize)?;
        plausible(p).then_some(p)
    };
    let absent = Some(Score { value: 0, min: bounds.min, max: bounds.max, new: true });
    let total = word(manager + 0x1c)?;
    if total == 0 {
        return absent;
    }
    let buckets = word(manager + 0x18)?;
    if total > 65536 || !(1..=65536).contains(&buckets) {
        return None;
    }
    let bucket = ptr(manager + 0x28)? + (key % buckets) as usize * 0x100;
    let count = word(bucket)?;
    if count > 31 || count > total {
        return None;
    }
    for i in 0..count as usize {
        let pair = bucket + 8 + i * 8;
        if word(pair)? != key {
            continue;
        }
        let index = word(pair + 4)?;
        if index >= 65536 {
            return None;
        }
        let slot = ptr(ptr(manager + 0x30)? + index as usize * 8)?;
        if word(slot + 4)? != key {
            return None;
        }
        let records = if unique { 1 } else { word(slot + 16)? };
        if records > 1024 {
            return None;
        }
        if records == 0 {
            return absent;
        }
        let start = ptr(slot + 8)?;
        for i in 0..records as usize {
            let record = start + i * 0x78;
            if !unique && word(record + 0x60)? != eid {
                continue;
            }
            let mut flag = [0];
            let mut bytes = [0; 8];
            if !read(record + 4, &mut flag) || !read(record + 8, &mut bytes) {
                return None;
            }
            let value = i32::try_from(i64::from_le_bytes(bytes)).ok()?;
            let min = if flag == [0] { bounds.min } else { bounds.floor };
            return (min..=bounds.max).contains(&value).then_some(Score {
                value,
                min,
                max: bounds.max,
                new: false,
            });
        }
        return absent;
    }
    absent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_pets_and_special_mounts() {
        assert_eq!(names::NPCS.len(), 4203 + 229 + 47);
        assert!(names::NPCS.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(definition(451), Some(("Delkin", true)));
        assert_eq!(definition(53214), Some(("Hernandian Guard", false)));
        assert_eq!(definition(1000368), Some(("Brown Dog", false)));
        assert_eq!(definition(1000335), Some(("Ashen Cat", false)));
        assert_eq!(definition(30072), Some(("Goose", false)));
        assert_eq!(definition(85001), Some(("Abyss Heuklang", true)));
        assert_eq!(definition(30048), Some(("Bear", false)));
        assert!(definition(1001618).is_none()); // Phoenix, Pet with Trust disabled.
        assert!(definition(1000389).is_none()); // Fish with isEnableFriendly.
        assert!(definition(1000812).is_none()); // Baby hedgehog, ordinary critter.
        assert!(definition(0).is_none());
    }

    #[test]
    fn radius_and_height() {
        let p = Vec3 { x: -1., y: 100., z: 20. };
        let a = Vec3 { x: 2., y: 97., z: 24. };
        assert_eq!(distance(p, a, 5), Some(5.));
        assert_eq!(distance(p, a, 4), None);
        assert_eq!(distance(p, Vec3 { y: 104., ..a }, 8), None);
        assert_eq!(distance(p, Vec3 { z: f32::NAN, ..a }, 8), None);
    }

    const BASE: usize = 0x10000;
    fn sample() -> Vec<u8> {
        let mut m = vec![0; 0x800];
        for (offset, value) in [
            (0x18, 2u32),
            (0x1c, 1),
            (0x28, 0x10100),
            (0x30, 0x10300),
            (0x200, 1),
            (0x208, 11),
            (0x20c, 3),
            (0x318, 0x10400),
            (0x404, 11),
            (0x408, 0x10500),
            (0x410, 2),
            (0x560, 101),
            (0x5d8, 102),
        ] {
            m[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        m[0x508..0x510].copy_from_slice(&(-54i64).to_le_bytes());
        m[0x57c] = 1;
        m[0x580..0x588].copy_from_slice(&73i64.to_le_bytes());
        m
    }

    fn get(m: &[u8], eid: u32, unique: bool) -> Option<Score> {
        lookup(
            |a, b| {
                let i = a - BASE;
                let Some(data) = m.get(i..i + b.len()) else { return false };
                b.copy_from_slice(data);
                true
            },
            BASE,
            11,
            eid,
            unique,
            Bounds::checked(-100, 0, 100).unwrap(),
        )
    }

    #[test]
    fn individual_scores_shared_scores_and_floor() {
        let m = sample();
        let a = get(&m, 101, false).unwrap();
        let b = get(&m, 102, false).unwrap();
        assert_eq!((a.value, b.value), (-54, 73));
        assert!(a.allows(-100));
        assert!(!b.allows(-1));
        assert_eq!(get(&m, 102, true), Some(a));
        assert_eq!(get(&m, 104, false).unwrap(), Score { value: 0, min: -100, max: 100, new: true });
    }

    #[test]
    fn unreadable_and_inconsistent_are_never_guessed_as_zero() {
        let mut m = sample();
        assert!(get(&m[..0x584], 102, false).is_none());
        m[0x580] = 0;
        assert!(!get(&m, 102, false).unwrap().new);
        m[0x580] = 101;
        assert!(get(&m, 102, false).is_none());
        m[0x404] = 12;
        assert!(get(&m, 101, false).is_none());
        m[0x200] = 32;
        assert!(get(&m, 101, false).is_none());
        assert!(Bounds::checked(-100, 0, 0).is_none());
    }
}
