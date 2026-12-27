//! Item keys for automatic gathering and hand catches. Use stable table
//! keys here, never the row numbers that move between game builds.

mod data;

pub use data::ITEMS;

/// Bounds the scratch space used while inspecting a rolled grant.
pub const MAX_OUTPUTS: usize = 3;

/// The item a living bag catch converts to. Corpses and carried animals
/// have no entry.
pub fn catch_item(character_key: u32) -> Option<u32> {
    data::CATCHES
        .binary_search_by_key(&character_key, |&(key, _)| key)
        .ok()
        .and_then(|i| data::CATCHES.get(i))
        .map(|&(_, item)| item)
}

/// All distinct possible outputs of a gather node, or empty for an
/// unknown record. A mining record can have more than one possible item.
pub fn node_items(gimmick_key: u32) -> &'static [u32] {
    data::NODES
        .binary_search_by_key(&gimmick_key, |&(key, _)| key)
        .ok()
        .and_then(|i| data::NODES.get(i))
        .map_or(&[], |&(_, items)| items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collect::COLLECT_RECORDS;
    use crate::species_table::{SpeciesClass, SPECIES};
    use std::collections::BTreeSet;

    #[test]
    fn menu_covers_all_gather_and_catch_items_once() {
        assert!(ITEMS.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(ITEMS.iter().all(|(key, name)| *key != 0 && !name.is_empty()));
        assert!(data::CATCHES.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(data::NODES.windows(2).all(|w| w[0].0 < w[1].0));

        let count = SPECIES
            .iter()
            .filter(|(_, c)| matches!(c, SpeciesClass::Bug | SpeciesClass::Fish | SpeciesClass::Critter))
            .count();
        assert_eq!(data::CATCHES.len(), count);
        assert_eq!(data::NODES.len(), COLLECT_RECORDS.len());
        let mut eligible: BTreeSet<_> = data::CATCHES.iter().map(|&(_, item)| item).collect();
        for &(key, _, _, _) in COLLECT_RECORDS {
            let items = node_items(key);
            assert!((1..=MAX_OUTPUTS).contains(&items.len()));
            assert!(items.windows(2).all(|w| w[0] < w[1]));
            if key != 1001081 {
                eligible.extend(items);
            }
        }
        assert_eq!(eligible, ITEMS.iter().map(|&(key, _)| key).collect());
    }

    #[test]
    fn stable_keys_identify_items_including_alternate_rewards() {
        assert_eq!(catch_item(1000856), Some(1001198)); // Camel Cricket
        assert_eq!(catch_item(1000786), Some(1001241)); // Ricefish
        assert_eq!(catch_item(30071), Some(1001779)); // Sparrow
        assert_eq!(node_items(17020003), &[757002]); // Marigold
        assert_eq!(node_items(1000183), &[1]); // Placed copper
        assert_eq!(node_items(1001255), &[1000555, 1000610, 1000689]); // Stone grades
        assert_eq!(catch_item(0), None);
        assert!(node_items(0).is_empty());
    }
}
