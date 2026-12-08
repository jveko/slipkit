//! The header and the Rust exports agree on every parameter name and its order.

use std::path::Path;

/// One declared function: its name and the names of its parameters.
type Declaration = (String, Vec<String>);

/// The parameter names every export declares, in file order.
const EXPECTED: [(&str, &[&str]); 9] = [
    ("slipkit_abi_version", &[]),
    ("slipkit_profiles", &[]),
    (
        "slipkit_preview",
        &[
            "document_json",
            "document_len",
            "profile",
            "profile_len",
            "options_json",
            "options_len",
        ],
    ),
    (
        "slipkit_encode",
        &[
            "document_json",
            "document_len",
            "profile",
            "profile_len",
            "options_json",
            "options_len",
        ],
    ),
    (
        "slipkit_print_tcp",
        &[
            "address",
            "address_len",
            "document_json",
            "document_len",
            "profile",
            "profile_len",
            "options_json",
            "options_len",
        ],
    ),
    ("slipkit_result_bytes", &["result", "len"]),
    ("slipkit_result_json", &["result", "len"]),
    ("slipkit_result_error", &["result", "len"]),
    ("slipkit_result_free", &["result"]),
];

/// Reports whether `character` continues an identifier.
fn is_identifier_char(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

/// Removes `/* */` comments, so a name quoted in prose is not read as code.
fn without_block_comments(text: &str) -> String {
    let mut code = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        code.push_str(&rest[..start]);
        match rest[start + 2..].find("*/") {
            Some(end) => rest = &rest[start + 2 + end + 2..],
            None => return code,
        }
    }
    code.push_str(rest);
    code
}

/// Returns the text between the first parentheses and the index just past them.
fn inside_parentheses(text: &str) -> (String, usize) {
    let open = text.find('(').expect("a declaration has parentheses");
    let mut depth = 0;
    for (index, character) in text[open..].char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return (text[open + 1..open + index].to_string(), open + index + 1);
                }
            }
            _ => {}
        }
    }
    panic!("a declaration closes its parentheses");
}

/// Returns the name of one C parameter, which is its last identifier.
fn c_parameter_name(parameter: &str) -> String {
    let parameter = parameter.trim();
    let start = parameter
        .char_indices()
        .rev()
        .find(|(_, character)| !is_identifier_char(*character))
        .map_or(0, |(index, character)| index + character.len_utf8());
    parameter[start..].to_string()
}

/// Returns the parameters of every `slipkit_*` declaration in the header.
fn header_declarations(source: &str) -> Vec<Declaration> {
    let source = without_block_comments(source);
    let mut declarations = Vec::new();
    let mut cursor = 0;
    while let Some(found) = source[cursor..].find("slipkit_") {
        let start = cursor + found;
        cursor = start + "slipkit_".len();
        if source[..start]
            .chars()
            .next_back()
            .is_some_and(is_identifier_char)
        {
            continue;
        }
        let Some(open) = source[start..].find('(').map(|index| start + index) else {
            continue;
        };
        let name = &source[start..open];
        if !name.chars().all(is_identifier_char) {
            continue;
        }
        let (parameters, after) = inside_parentheses(&source[open..]);
        cursor = open + after;
        let parameters = parameters.trim();
        let names = if parameters.is_empty() || parameters == "void" {
            Vec::new()
        } else {
            parameters
                .split(',')
                .filter(|parameter| !parameter.trim().is_empty())
                .map(c_parameter_name)
                .collect::<Vec<_>>()
        };
        declarations.push((name.to_string(), names));
    }
    declarations
}

/// Returns the parameters of every `slipkit_*` export in the Rust source.
fn rust_declarations(source: &str) -> Vec<Declaration> {
    let mut declarations = Vec::new();
    let mut cursor = 0;
    while let Some(found) = source[cursor..].find("fn slipkit_") {
        let start = cursor + found + "fn ".len();
        let open = source[start..]
            .find('(')
            .map(|index| start + index)
            .expect("an export has a parameter list");
        let name = source[start..open].to_string();
        let (parameters, after) = inside_parentheses(&source[open..]);
        cursor = open + after;
        let parameters = parameters.trim();
        let names = if parameters.is_empty() {
            Vec::new()
        } else {
            parameters
                .split(',')
                .filter(|parameter| !parameter.trim().is_empty())
                .map(|parameter| {
                    parameter
                        .split(':')
                        .next()
                        .expect("a parameter has a name")
                        .trim()
                        .to_string()
                })
                .collect::<Vec<_>>()
        };
        declarations.push((name, names));
    }
    declarations
}

/// Checks one parsed file against [`EXPECTED`].
fn assert_declarations(what: &str, found: Vec<Declaration>) {
    let expected: Vec<Declaration> = EXPECTED
        .iter()
        .map(|(name, parameters)| {
            (
                name.to_string(),
                parameters
                    .iter()
                    .map(|parameter| parameter.to_string())
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        found, expected,
        "{what} names every parameter in the order of the exports"
    );
}

#[test]
fn the_header_names_every_parameter_in_the_order_of_the_exports() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let header = std::fs::read_to_string(root.join("include").join("slipkit.h"))
        .expect("the header is UTF-8");
    let exports =
        std::fs::read_to_string(root.join("src").join("abi.rs")).expect("the exports are UTF-8");
    assert_declarations("the header", header_declarations(&header));
    assert_declarations("the exports", rust_declarations(&exports));
}
