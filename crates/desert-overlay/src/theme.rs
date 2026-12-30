//! The INI, live menu and offline preview share one list of accent colours.
use desert_ui::Color;

#[derive(Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub accent: Color,
}

pub const DEFAULT: Theme = Theme { name: "banner", accent: [225, 189, 119, 255] };

/// Keep the saved names and picker order stable across upgrades.
pub const ALL: &[Theme] = &[
    Theme { name: "classic", accent: [146, 175, 244, 255] },
    Theme { name: "parchment", accent: [236, 210, 176, 255] },
    Theme { name: "gilded", accent: [255, 216, 111, 255] },
    Theme { name: "splash", accent: [241, 133, 109, 255] },
    DEFAULT,
    Theme { name: "steel", accent: [147, 203, 219, 255] },
];

impl Theme {
    pub fn by_name(name: &str) -> Option<&'static Theme> {
        ALL.iter().find(|theme| theme.name.eq_ignore_ascii_case(name.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_saved_theme_has_a_distinct_accent_and_round_trips() {
        assert_eq!(Theme::by_name(" Banner "), Some(&DEFAULT));
        let mut accents = std::collections::HashSet::new();
        for theme in ALL {
            assert_eq!(Theme::by_name(&theme.name.to_uppercase()), Some(theme));
            assert!(accents.insert(theme.accent));
        }
    }
}
