/// Conservative stack ceilings from iteminfo (Steam 27311695). The game
/// may allow larger stacks. Only known gather outputs can use a full bag.
/// `gimmick_real` checks all of these against the extracted tables.
pub fn stack_ceiling(item: u32) -> Option<u32> {
    const HUNDRED: &[u32] = &[
        22008, 710001, 720001, 720002, 720003, 720004, 720010, 721501, 721502, 721503,
        721504, 721505, 721506, 750002, 750003, 750004, 750006, 750008, 750019, 750024,
        750025, 750030, 750035, 750041, 751004, 751103, 751104, 751105, 751106, 751107,
        751108, 751109, 751110, 751111, 751112, 751118, 751122, 751123, 751127, 751128,
        751132, 751133, 751134, 756513, 756601, 756604, 756701, 756802, 756803, 756804,
        756901, 757002, 757004, 757006, 757007, 757009, 757010, 757011, 757012, 757013,
        1000081, 1000142, 1000396, 1000397, 1000398, 1000400, 1000431, 1000469, 1000489, 1000518, 1000538,
        1000541, 1000544, 1000555, 1000564, 1000565, 1000610, 1000642, 1000689, 1000750, 1001187,
        1001190, 1001566, 1001567, 1001568, 1001569, 1001570, 1001668, 1001670, 1001671, 1001672,
        1001673, 1001674, 1001675, 1001676, 1001677, 1001705, 1001706, 1001843, 1002080, 1002090,
        1004459, 1004460, 1004461, 1004462,
    ];
    match item {
        1 => Some(100_000),
        1000562 | 1002063 | 1004112 => Some(50),
        _ => HUNDRED.binary_search(&item).ok().map(|_| 100),
    }
}

/// A configured limit can tighten the archive limit. Neither an existing
/// oversized stack nor a user override proves the next grant fits.
pub fn stacked_count(item: u32, current: i64, grant: u32, limit: u32) -> Option<i64> {
    if current < 2 || grant == 0 { return None; }
    let after = current.checked_add(i64::from(grant))?;
    (after <= i64::from(stack_ceiling(item)?.min(limit))).then_some(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_bag_uses_the_lower_limit_and_rejects_unproven_stacks() {
        assert_eq!(stacked_count(1004112, 19, 31, 999), Some(50));
        assert_eq!(stacked_count(1004112, 20, 31, 999), None);
        assert_eq!(stacked_count(1000431, 69, 31, 999), Some(100));
        assert_eq!(stacked_count(1000431, 70, 31, 999), None);
        assert_eq!(stacked_count(757002, 69, 31, 999), Some(100));
        assert_eq!(stacked_count(757002, 70, 31, 999), None);
        assert_eq!(stacked_count(757002, 347, 217, 999), None);
        assert_eq!(stacked_count(757002, 20, 31, 50), None);
        assert_eq!(stacked_count(1000562, 49, 2, 999), None);
        assert_eq!(stacked_count(123456, 2, 1, 999), None);
        for invalid in [-1, 0, 1, i64::MAX] {
            assert_eq!(stacked_count(757002, invalid, 1, 999), None);
        }
    }
}
