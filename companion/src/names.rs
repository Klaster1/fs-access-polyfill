//! Cleans the texts that come from a page before a dialog shows them.

use serde::Serialize;

use crate::protocol::FileType;

const MAX_NAME: usize = 200;

fn is_hidden_control(c: char) -> bool {
    // Control characters, and the characters that change the direction or the line of a text.
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

pub fn single_line(text: &str) -> String {
    text.chars().filter(|&c| !is_hidden_control(c)).collect()
}

/// Cuts the middle of a long text, which keeps a domain ending and a file extension visible.
pub fn shorten(text: &str, limit: usize) -> String {
    let characters: Vec<char> = single_line(text).chars().collect();
    if characters.len() <= limit {
        return characters.into_iter().collect();
    }
    let head = (limit - 1) / 2;
    let tail = limit - 1 - head;
    let mut short: String = characters[..head].iter().collect();
    short.push('…');
    short.extend(&characters[characters.len() - tail..]);
    short
}

/// The name that the save dialog starts with, cleaned as Chrome does it.
pub fn suggested_name(name: &str) -> Option<String> {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let kept: String = last
        .chars()
        .filter(|&c| !is_hidden_control(c) && !r#"<>:"|?*"#.contains(c))
        .collect();
    let mut name = trim_end(&kept).trim_start().to_string();

    if let Some((stem, extension)) = name.rsplit_once('.') {
        // Windows acts on these files without opening them.
        let dangerous = ["lnk", "scf", "url", "local"];
        if dangerous.iter().any(|d| extension.eq_ignore_ascii_case(d)) {
            name = format!("{stem}.download");
        }
    }
    if name.chars().count() > MAX_NAME {
        let extension = name
            .rfind('.')
            .map(|dot| &name[dot..])
            .filter(|extension| extension.len() <= 17)
            .unwrap_or_default();
        let stem: String = name.chars().take(MAX_NAME - extension.len()).collect();
        name = trim_end(&format!("{stem}{extension}")).to_string();
    }
    if is_device(&name) {
        name.insert(0, '_');
    }
    (!name.is_empty()).then_some(name)
}

fn trim_end(name: &str) -> &str {
    name.trim_end_matches(|c: char| c == '.' || c.is_whitespace())
}

fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let number = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    number.is_some_and(|n| {
        let mut digits = n.chars();
        matches!(digits.next(), Some('0'..='9' | '¹' | '²' | '³')) && digits.next().is_none()
    })
}

/// An entry of the file type list. The extensions have no dot.
#[derive(Debug, PartialEq, Serialize)]
pub struct Filter {
    pub name: String,
    pub extensions: Vec<String>,
}

pub fn filters(types: &[FileType], exclude_all: bool) -> Vec<Filter> {
    let mut filters: Vec<Filter> = types
        .iter()
        .filter_map(|file_type| {
            let extensions: Vec<String> = file_type
                .extensions
                .iter()
                .filter(|extension| is_extension(extension))
                .map(|extension| extension[1..].to_string())
                .collect();
            if extensions.is_empty() {
                return None;
            }
            let mut name = shorten(&file_type.description, 80);
            if name.is_empty() {
                name = format!("*.{}", extensions.join(";*."));
            }
            Some(Filter { name, extensions })
        })
        .collect();
    if !exclude_all || filters.is_empty() {
        filters.push(Filter {
            name: "All files".into(),
            extensions: vec!["*".into()],
        });
    }
    filters
}

/// A dot and up to 16 characters that can't form a pattern of their own.
fn is_extension(text: &str) -> bool {
    text.strip_prefix('.').is_some_and(|rest| {
        (1..=16).contains(&rest.len())
            && rest
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".+_-".contains(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_a_suggested_name() {
        fn clean(name: &str) -> String {
            suggested_name(name).unwrap_or_default()
        }
        assert_eq!(clean("data.json"), "data.json");
        assert_eq!(clean(r"..\..\a/b\evil.txt"), "evil.txt");
        assert_eq!(clean("a<b>c:d\"e|f?g*h\u{0}\u{202e}.txt"), "abcdefgh.txt");
        assert_eq!(clean("name. . ."), "name");
        assert_eq!(clean(".gitignore"), ".gitignore");
        assert_eq!(clean("CON"), "_CON");
        assert_eq!(clean("com1.tar.gz"), "_com1.tar.gz");
        assert_eq!(clean("console.log"), "console.log");
        for ending in ["lnk", "SCF", "url", "local"] {
            assert_eq!(clean(&format!("a.{ending}.")), "a.download");
        }
        assert_eq!(suggested_name(".. "), None);
        assert_eq!(suggested_name("folder/"), None);
        let long = clean(&format!("{}.json", "é".repeat(300)));
        assert_eq!(long.chars().count(), MAX_NAME);
        assert!(long.ends_with(".json"));
    }

    fn file_type(description: &str, extensions: &[&str]) -> FileType {
        FileType {
            description: description.into(),
            extensions: extensions.iter().map(|e| e.to_string()).collect(),
        }
    }

    fn filter(name: &str, extensions: &[&str]) -> Filter {
        Filter {
            name: name.into(),
            extensions: extensions.iter().map(|e| e.to_string()).collect(),
        }
    }

    #[test]
    fn builds_filters_and_drops_bad_extensions() {
        let types = [
            file_type("Nothing valid", &["*.exe", ".a;*.exe", "json", "."]),
            file_type("Data", &[".json", ".*", ".tar.gz"]),
            file_type("", &[".txt", ".md"]),
        ];
        assert_eq!(
            filters(&types, false),
            [
                filter("Data", &["json", "tar.gz"]),
                filter("*.txt;*.md", &["txt", "md"]),
                filter("All files", &["*"]),
            ]
        );
        assert_eq!(filters(&types, true).len(), 2);
        assert_eq!(filters(&[], true), [filter("All files", &["*"])]);
    }

    #[test]
    fn shortens_the_middle_of_a_long_text() {
        assert_eq!(shorten("abcdefghij", 7), "abc…hij");
        assert_eq!(shorten("a\nb\u{2067}c", 7), "abc");
    }
}
