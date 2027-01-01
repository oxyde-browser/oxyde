//! What the `sandbox` attribute of an `<iframe>` takes away from the
//! document of the frame (HTML Standard §7.1.5, "Sandboxing").
//!
//! KNOWN LIMITS: only the restrictions below are enforced; pop-ups and
//! dialogs need none, since windows open neither yet. The `sandbox`
//! directive of a content security policy is not read.

/// A set of restrictions. The default is none; restrictions only add up:
/// a frame has those of its own element and those of the document that
/// holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sandbox(u8);

const SCRIPTS: u8 = 1;
const ORIGIN: u8 = 1 << 1;
const FORMS: u8 = 1 << 2;
const TOP_NAVIGATION: u8 = 1 << 3;
const TOP_NAVIGATION_BY_USER: u8 = 1 << 4;
const ALL: u8 = SCRIPTS | ORIGIN | FORMS | TOP_NAVIGATION | TOP_NAVIGATION_BY_USER;

impl Sandbox {
    /// Restrictions that the attribute `sandbox` of value `tokens` sets;
    /// none without the attribute, all of them when it is empty.
    #[must_use]
    pub fn of_attribute(tokens: Option<&str>) -> Self {
        let Some(tokens) = tokens else {
            return Self::default();
        };
        let mut blocked = ALL;
        for token in tokens.split_ascii_whitespace() {
            blocked &= !match token.to_ascii_lowercase().as_str() {
                "allow-scripts" => SCRIPTS,
                "allow-same-origin" => ORIGIN,
                "allow-forms" => FORMS,
                "allow-top-navigation" => TOP_NAVIGATION | TOP_NAVIGATION_BY_USER,
                "allow-top-navigation-by-user-activation" => TOP_NAVIGATION_BY_USER,
                _ => 0,
            };
        }
        Self(blocked)
    }

    /// The restrictions of both sets.
    #[must_use]
    pub const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The set as a number, to be carried to another process.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The set that [`Sandbox::bits`] gave; unknown bits are dropped.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits & ALL)
    }

    /// No script of the document runs, nor any `on…` attribute.
    #[must_use]
    pub const fn blocks_scripts(self) -> bool {
        self.0 & SCRIPTS != 0
    }

    /// The document has an origin of its own, that no other document has.
    #[must_use]
    pub const fn is_opaque(self) -> bool {
        self.0 & ORIGIN != 0
    }

    /// The forms of the document are not sent.
    #[must_use]
    pub const fn blocks_forms(self) -> bool {
        self.0 & FORMS != 0
    }

    /// The document may not navigate the page at the top; `by_user`: as
    /// the user follows one of its links.
    #[must_use]
    pub const fn blocks_top_navigation(self, by_user: bool) -> bool {
        let bit = if by_user {
            TOP_NAVIGATION_BY_USER
        } else {
            TOP_NAVIGATION
        };
        self.0 & bit != 0
    }

    /// The document is under a `sandbox` attribute, whatever it allows.
    /// (One that allows everything known here counts as none.)
    #[must_use]
    pub const fn restricts(self) -> bool {
        self.0 != 0
    }
}

#[cfg(test)]
mod tests {
    use super::Sandbox;

    #[test]
    fn the_attribute_blocks_all_that_it_does_not_allow() {
        let none = Sandbox::of_attribute(None);
        assert!(!none.restricts());
        let all = Sandbox::of_attribute(Some(""));
        assert!(all.blocks_scripts() && all.is_opaque() && all.blocks_forms());
        assert!(all.blocks_top_navigation(false) && all.blocks_top_navigation(true));
        let some = Sandbox::of_attribute(Some(
            " Allow-Scripts\n unknown allow-top-navigation-by-user-activation",
        ));
        assert!(!some.blocks_scripts() && some.is_opaque() && some.blocks_forms());
        assert!(some.blocks_top_navigation(false) && !some.blocks_top_navigation(true));
        // Restrictions add up, and survive the trip to another process.
        assert_eq!(some.and(all), all);
        assert_eq!(none.and(some), some);
        assert_eq!(Sandbox::from_bits(some.bits()), some);
    }
}
