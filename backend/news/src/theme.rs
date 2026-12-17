//! Typed, allowlisted presentation settings decoupled from persistence (#34).
//!
//! Server defaults come from optional `NEWS_PAPER`, `NEWS_DENSITY`, and `NEWS_FONT`
//! environment variables. Reader query overrides (`?paper=`, `?density=`, `?font=`)
//! are strictly allowlisted; unknown values are silently ignored and never reflected.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    Cream,
    White,
    Sepia,
    Night,
}
impl Paper {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "cream" => Some(Self::Cream),
            "white" => Some(Self::White),
            "sepia" => Some(Self::Sepia),
            "night" | "dark" => Some(Self::Night),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cream => "cream",
            Self::White => "white",
            Self::Sepia => "sepia",
            Self::Night => "night",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Compact,
    Comfortable,
    Spacious,
}
impl Density {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "compact" => Some(Self::Compact),
            "comfortable" => Some(Self::Comfortable),
            "spacious" => Some(Self::Spacious),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
            Self::Spacious => "spacious",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontFamily {
    Editorial,
    Serif,
    Sans,
}
impl FontFamily {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "editorial" => Some(Self::Editorial),
            "serif" => Some(Self::Serif),
            "sans" => Some(Self::Sans),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Editorial => "editorial",
            Self::Serif => "serif",
            Self::Sans => "sans",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub paper: Paper,
    pub density: Density,
    pub font: FontFamily,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            paper: Paper::Cream,
            density: Density::Comfortable,
            font: FontFamily::Editorial,
        }
    }
}

impl Theme {
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let defaults = Self::default();
        Self {
            paper: get("NEWS_PAPER")
                .as_deref()
                .and_then(Paper::parse)
                .unwrap_or(defaults.paper),
            density: get("NEWS_DENSITY")
                .as_deref()
                .and_then(Density::parse)
                .unwrap_or(defaults.density),
            font: get("NEWS_FONT")
                .as_deref()
                .and_then(FontFamily::parse)
                .unwrap_or(defaults.font),
        }
    }

    pub fn with_query(
        self,
        paper: Option<&str>,
        density: Option<&str>,
        font: Option<&str>,
    ) -> Self {
        Self {
            paper: paper.and_then(Paper::parse).unwrap_or(self.paper),
            density: density.and_then(Density::parse).unwrap_or(self.density),
            font: font.and_then(FontFamily::parse).unwrap_or(self.font),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlists_theme_values_and_ignores_untrusted_inputs() {
        let base = Theme::from_lookup(|k| match k {
            "NEWS_PAPER" => Some("sepia".into()),
            "NEWS_DENSITY" => Some("compact".into()),
            "NEWS_FONT" => Some("sans".into()),
            _ => None,
        });
        assert_eq!(base.paper, Paper::Sepia);
        assert_eq!(base.density, Density::Compact);
        assert_eq!(base.font, FontFamily::Sans);

        let safe = base.with_query(Some("\"><script>"), Some("unknown"), Some("serif"));
        assert_eq!(safe.paper, Paper::Sepia);
        assert_eq!(safe.density, Density::Compact);
        assert_eq!(safe.font, FontFamily::Serif);
    }
}
