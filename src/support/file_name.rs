//! A title as the name of a downloaded file.

/// Longer names are cut; most file systems take 255 bytes, and accents take two.
const MAX_LETTERS: usize = 100;

/// Characters no common file system takes, and those that reorder the text around them.
fn is_unsafe(c: char) -> bool {
    c.is_control() || r#"/\:*?"<>|"#.contains(c) || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// The title without what a file name cannot hold, and without the extension it may already end in. `None` when
/// nothing readable is left.
pub fn file_stem(title: &str, extension: &str) -> Option<String> {
    let cleaned: String = title.chars().map(|c| if is_unsafe(c) { ' ' } else { c }).collect();
    let mut words = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let suffix = format!(".{extension}");
    if let Some(start) = words.len().checked_sub(suffix.len())
        && words.get(start..).is_some_and(|end| end.eq_ignore_ascii_case(&suffix))
    {
        words.truncate(start);
    }
    let cut: String = words.chars().take(MAX_LETTERS).collect();
    let stem = cut.trim_matches(|c: char| c == '.' || c.is_whitespace());
    (!stem.is_empty()).then(|| stem.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_keeps_its_accents_and_loses_what_a_file_name_cannot_hold() {
        assert_eq!(
            file_stem("Procuração: João/Maria", "pdf").as_deref(),
            Some("Procuração João Maria")
        );
        assert_eq!(file_stem("../../etc", "pdf").as_deref(), Some("etc"));
        assert_eq!(file_stem("a\u{202e}fdp\r\n.exe", "pdf").as_deref(), Some("a fdp .exe"));
    }

    #[test]
    fn the_extension_is_not_written_twice() {
        assert_eq!(file_stem("contrato.PDF", "pdf").as_deref(), Some("contrato"));
        assert_eq!(file_stem("é.png", "pdf").as_deref(), Some("é.png"));
    }

    #[test]
    fn nothing_readable_gives_no_name() {
        assert_eq!(file_stem(" ./. ", "pdf"), None);
        assert_eq!(file_stem(".pdf", "pdf"), None);
    }
}
