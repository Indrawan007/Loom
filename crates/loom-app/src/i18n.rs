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

/// Formats folder slugs like `"Bab-01-Kabut-di-Pelabuhan"` into clean human labels
/// like `"Bab 01 · Kabut di Pelabuhan"` for UI display while keeping underlying paths untouched.
pub fn humanize_group_name(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }

    let tokens: Vec<&str> = trimmed
        .split(['-', '_'])
        .filter(|s| !s.is_empty())
        .collect();

    if tokens.len() >= 3
        && tokens[0].eq_ignore_ascii_case("bab")
        && tokens[1].chars().all(|c| c.is_ascii_digit())
    {
        let rest = tokens[2..].join(" ");
        return format!("{} {} · {}", tokens[0], tokens[1], rest);
    }

    if tokens.len() >= 3
        && (tokens[0].eq_ignore_ascii_case("chapter") || tokens[0].eq_ignore_ascii_case("ch"))
        && tokens[1].chars().all(|c| c.is_ascii_digit())
    {
        let rest = tokens[2..].join(" ");
        return format!("{} {} · {}", tokens[0], tokens[1], rest);
    }

    tokens.join(" ")
}

/// Formats word counts with subtle dot/comma thousands separators according to locale.
pub fn format_count(n: usize, locale: UiLocale) -> String {
    let sep = match locale {
        UiLocale::Id => '.',
        UiLocale::En => ',',
    };
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (digits.len() - idx) % 3 == 0 {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn humanizes_chapter_and_category_folder_names() {
        assert_eq!(
            humanize_group_name("Bab-01-Kabut-di-Pelabuhan"),
            "Bab 01 · Kabut di Pelabuhan"
        );
        assert_eq!(
            humanize_group_name("Chapter_02_Storm_Watch"),
            "Chapter 02 · Storm Watch"
        );
        assert_eq!(humanize_group_name("Characters"), "Characters");
    }

    #[test]
    fn formats_word_counts_with_locale_thousands_separator() {
        assert_eq!(format_count(842, UiLocale::Id), "842");
        assert_eq!(format_count(12_450, UiLocale::Id), "12.450");
        assert_eq!(format_count(12_450, UiLocale::En), "12,450");
    }
}
