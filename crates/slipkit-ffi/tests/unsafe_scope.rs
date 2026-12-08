//! The unsafe-scope rule: raw pointers and the allow attribute live in four files.

use std::path::{Path, PathBuf};

/// Files allowed to hold unsafe code or the unsafe allow attribute.
const ALLOWED: [&str; 4] = [
    "src/abi.rs",
    "tests/common/mod.rs",
    "tests/ownership.rs",
    "tests/unsafe_scope.rs",
];

/// Collects every Rust file below `directory`, skipping `target`.
fn collect(directory: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(directory).expect("the directory is readable") {
        let entry = entry.expect("the directory entry is readable");
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            collect(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// Removes `//` line comments and `/* */` block comments.
///
/// Prose may name unsafe code, so only the code is searched. A comment marker
/// inside a string, char or raw string literal is literal text, so literals are
/// copied whole instead of scanned.
fn without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut code = String::with_capacity(text.len());
    let mut cursor = 0;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'/' if bytes.get(cursor + 1) == Some(&b'/') => {
                cursor = text[cursor..]
                    .find('\n')
                    .map_or(bytes.len(), |index| cursor + index + 1);
            }
            b'/' if bytes.get(cursor + 1) == Some(&b'*') => {
                let mut depth = 1;
                cursor += 2;
                while cursor < bytes.len() && depth > 0 {
                    if bytes[cursor..].starts_with(b"/*") {
                        depth += 1;
                        cursor += 2;
                    } else if bytes[cursor..].starts_with(b"*/") {
                        depth -= 1;
                        cursor += 2;
                    } else {
                        cursor += 1;
                    }
                }
            }
            b'"' => {
                let end = string_end(bytes, cursor);
                code.push_str(&text[cursor..end]);
                cursor = end;
            }
            b'\'' => {
                let end = char_end(bytes, cursor);
                code.push_str(&text[cursor..end]);
                cursor = end;
            }
            _ => {
                let end = raw_string_end(bytes, cursor).unwrap_or_else(|| {
                    let character = text[cursor..]
                        .chars()
                        .next()
                        .expect("a byte starts a character");
                    cursor + character.len_utf8()
                });
                code.push_str(&text[cursor..end]);
                cursor = end;
            }
        }
    }
    code
}

/// Returns the end of the string literal that starts at `start`.
fn string_end(bytes: &[u8], start: usize) -> usize {
    let mut cursor = start + 1;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'\\' => cursor += 2,
            b'"' => return cursor + 1,
            _ => cursor += 1,
        }
    }
    bytes.len()
}

/// Returns the end of the char literal that starts at `start`.
///
/// A lifetime such as `'a` starts with the same byte, so it is returned as the
/// single quote alone.
fn char_end(bytes: &[u8], start: usize) -> usize {
    let next = bytes.get(start + 1).copied();
    if next.is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.get(start + 2) != Some(&b'\'')
    {
        return start + 1;
    }
    let mut cursor = start + 1;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'\\' => cursor += 2,
            b'\'' => return cursor + 1,
            _ => cursor += 1,
        }
    }
    bytes.len()
}

/// Returns the end of the raw string literal that starts at `start`, if any.
///
/// Handles `r"..."`, `r#"..."#` and their `b` and `c` prefixes.
fn raw_string_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut cursor = start;
    if matches!(bytes.get(cursor), Some(&b'b' | &b'c')) {
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'r') {
        return None;
    }
    cursor += 1;
    let mut hashes = 0;
    while bytes.get(cursor) == Some(&b'#') {
        hashes += 1;
        cursor += 1;
    }
    if bytes.get(cursor) != Some(&b'"') {
        return None;
    }
    cursor += 1;
    while cursor < bytes.len() {
        if bytes[cursor] == b'"' {
            let mut close = cursor + 1;
            let mut seen = 0;
            while seen < hashes && bytes.get(close) == Some(&b'#') {
                seen += 1;
                close += 1;
            }
            if seen == hashes {
                return Some(close);
            }
        }
        cursor += 1;
    }
    Some(bytes.len())
}

/// Reports whether `text` holds `word` with no word character beside it.
fn contains_word(text: &str, word: &str) -> bool {
    let bytes = text.as_bytes();
    text.match_indices(word).any(|(index, _)| {
        let before = index.checked_sub(1).map(|index| bytes[index]);
        let after = bytes.get(index + word.len()).copied();
        !before.is_some_and(is_word_byte) && !after.is_some_and(is_word_byte)
    })
}

/// Reports whether `byte` continues an identifier.
fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

#[test]
fn a_comment_marker_in_a_string_does_not_hide_unsafe_code() {
    let sample = r##"
const _: &str = "tests/*.rs";
#[allow(unsafe_code)]
mod marker {
    pub unsafe trait Marker {}
}
"##;
    let code = without_comments(sample);
    assert!(
        code.contains("#[allow(unsafe_code)]"),
        "a marker inside a string is not a comment"
    );
    assert!(
        contains_word(&code, "unsafe"),
        "unsafe after a marker inside a string is still seen"
    );
}

#[test]
fn unsafe_lives_only_in_the_allowed_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect(root, &mut files);
    let mut checked = 0;
    for file in &files {
        let relative = file
            .strip_prefix(root)
            .expect("the file is below the crate");
        let relative = relative.to_string_lossy().replace('\\', "/");
        if ALLOWED.contains(&relative.as_str()) {
            continue;
        }
        let text = std::fs::read_to_string(file).expect("a Rust file is UTF-8");
        let code = without_comments(&text);
        assert!(
            !contains_word(&code, "unsafe"),
            "{relative} names `unsafe` outside its comments"
        );
        assert!(
            !code.contains("unsafe_code"),
            "{relative} names `unsafe_code` outside its comments"
        );
        checked += 1;
    }
    for allowed in ALLOWED {
        assert!(root.join(allowed).is_file(), "{allowed} exists");
    }
    assert!(checked > 0, "the walk checked at least one file");
}
