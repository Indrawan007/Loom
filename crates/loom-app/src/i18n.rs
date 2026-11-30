/// Supported UI display languages for Loom (Bahasa Indonesia & English).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiLocale {
    #[default]
    Id,
    En,
}

impl UiLocale {
    pub fn from_code(code: &str) -> Self {
        if code.trim().to_ascii_lowercase().starts_with("en") {
            Self::En
        } else {
            Self::Id
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::En => "en",
        }
    }

    pub fn tr(self, id_text: &'static str, en_text: &'static str) -> &'static str {
        match self {
            Self::Id => id_text,
            Self::En => en_text,
        }
    }
}
