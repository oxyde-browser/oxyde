//! Interface language.
//!
//! The interface ships in English and keeps French as a second language.
//! There is no catalogue to load: each text is written in both languages
//! where it is used, and [`Lang::pick`] returns the one to show. Adding a
//! language means adding a variant here and an argument to `pick`, which
//! the compiler then requires at every call.

/// Language of the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    /// English, the default.
    #[default]
    En,
    /// French.
    Fr,
}

impl Lang {
    /// Every language, in the order shown in the settings.
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Fr];

    /// Value stored in the settings file.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fr => "fr",
        }
    }

    /// Language for a stored value; anything unknown is English.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("fr") {
            Lang::Fr
        } else {
            Lang::En
        }
    }

    /// Name of the language, written in that language.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Fr => "Français",
        }
    }

    /// The text for this language.
    #[must_use]
    pub const fn pick<T: Copy>(self, en: T, fr: T) -> T {
        match self {
            Lang::En => en,
            Lang::Fr => fr,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Lang;

    #[test]
    fn codes_round_trip_and_unknown_values_fall_back_to_english() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), lang);
        }
        assert_eq!(Lang::from_code("FR"), Lang::Fr);
        assert_eq!(Lang::from_code("de"), Lang::En);
        assert_eq!(Lang::from_code(""), Lang::En);
        assert_eq!(Lang::default(), Lang::En);
        assert_eq!(Lang::Fr.pick("Close", "Fermer"), "Fermer");
    }
}
