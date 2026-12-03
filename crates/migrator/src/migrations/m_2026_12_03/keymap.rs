use std::ops::Range;

use tree_sitter::{Query, QueryMatch};

use crate::{MigrationPatterns, patterns::KEYMAP_ACTION_STRING_PATTERN};

const ACTION_WITH_ARGUMENT: &str = r#"(document
    (array
        (object
            (pair
                key: (string (string_content) @name)
                value: (object
                    (pair
                        value: (array . (string (string_content) @action_name))
                    )
                )
            )
        )
    )
    (#eq? @name "bindings")
)"#;

pub(crate) const KEYMAP_PATTERNS: MigrationPatterns = &[
    (KEYMAP_ACTION_STRING_PATTERN, rename_action),
    (ACTION_WITH_ARGUMENT, rename_action),
];

fn rename_action(
    contents: &str,
    mat: &QueryMatch,
    query: &Query,
) -> Option<(Range<usize>, String)> {
    let action_name = query.capture_index_for_name("action_name")?;
    let range = mat
        .nodes_for_capture_index(action_name)
        .next()?
        .byte_range();
    let name = contents.get(range.clone())?;
    let replacement = match name {
        "install_cli::RegisterZedScheme" => "install_cli::RegisterLineloftScheme".into(),
        "feedback::EmailZed" | "feedback::EmailLineloft" => "feedback::OpenSupport".into(),
        _ => {
            if let Some(name) = name.strip_prefix("zed::") {
                format!("lineloft::{}", name.replace("Zed", "Lineloft"))
            } else {
                format!("lineloft_actions::{}", name.strip_prefix("zed_actions::")?)
            }
        }
    };
    Some((range, replacement))
}
