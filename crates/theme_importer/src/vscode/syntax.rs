use indexmap::IndexMap;
use serde::Deserialize;
use strum::EnumIter;

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum VsCodeTokenScope {
    One(String),
    Many(Vec<String>),
}

#[derive(Debug, Deserialize)]
pub struct VsCodeTokenColor {
    pub name: Option<String>,
    pub scope: Option<VsCodeTokenScope>,
    pub settings: VsCodeTokenColorSettings,
}

#[derive(Debug, Deserialize)]
pub struct VsCodeTokenColorSettings {
    pub foreground: Option<String>,
    pub background: Option<String>,
    #[serde(rename = "fontStyle")]
    pub font_style: Option<String>,
}

#[derive(Debug, PartialEq, Copy, Clone, EnumIter)]
pub enum LineloftSyntaxToken {
    Attribute,
    Boolean,
    Comment,
    CommentDoc,
    Constant,
    Constructor,
    Embedded,
    Emphasis,
    EmphasisStrong,
    Enum,
    Function,
    Hint,
    Keyword,
    Label,
    LinkText,
    LinkUri,
    Number,
    Operator,
    Predictive,
    Preproc,
    Primary,
    Property,
    Punctuation,
    PunctuationBracket,
    PunctuationDelimiter,
    PunctuationListMarker,
    PunctuationSpecial,
    String,
    StringEscape,
    StringRegex,
    StringSpecial,
    StringSpecialSymbol,
    Tag,
    TextLiteral,
    Title,
    Type,
    Variable,
    VariableSpecial,
    Variant,
}

impl std::fmt::Display for LineloftSyntaxToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                LineloftSyntaxToken::Attribute => "attribute",
                LineloftSyntaxToken::Boolean => "boolean",
                LineloftSyntaxToken::Comment => "comment",
                LineloftSyntaxToken::CommentDoc => "comment.doc",
                LineloftSyntaxToken::Constant => "constant",
                LineloftSyntaxToken::Constructor => "constructor",
                LineloftSyntaxToken::Embedded => "embedded",
                LineloftSyntaxToken::Emphasis => "emphasis",
                LineloftSyntaxToken::EmphasisStrong => "emphasis.strong",
                LineloftSyntaxToken::Enum => "enum",
                LineloftSyntaxToken::Function => "function",
                LineloftSyntaxToken::Hint => "hint",
                LineloftSyntaxToken::Keyword => "keyword",
                LineloftSyntaxToken::Label => "label",
                LineloftSyntaxToken::LinkText => "link_text",
                LineloftSyntaxToken::LinkUri => "link_uri",
                LineloftSyntaxToken::Number => "number",
                LineloftSyntaxToken::Operator => "operator",
                LineloftSyntaxToken::Predictive => "predictive",
                LineloftSyntaxToken::Preproc => "preproc",
                LineloftSyntaxToken::Primary => "primary",
                LineloftSyntaxToken::Property => "property",
                LineloftSyntaxToken::Punctuation => "punctuation",
                LineloftSyntaxToken::PunctuationBracket => "punctuation.bracket",
                LineloftSyntaxToken::PunctuationDelimiter => "punctuation.delimiter",
                LineloftSyntaxToken::PunctuationListMarker => "punctuation.list_marker",
                LineloftSyntaxToken::PunctuationSpecial => "punctuation.special",
                LineloftSyntaxToken::String => "string",
                LineloftSyntaxToken::StringEscape => "string.escape",
                LineloftSyntaxToken::StringRegex => "string.regex",
                LineloftSyntaxToken::StringSpecial => "string.special",
                LineloftSyntaxToken::StringSpecialSymbol => "string.special.symbol",
                LineloftSyntaxToken::Tag => "tag",
                LineloftSyntaxToken::TextLiteral => "text.literal",
                LineloftSyntaxToken::Title => "title",
                LineloftSyntaxToken::Type => "type",
                LineloftSyntaxToken::Variable => "variable",
                LineloftSyntaxToken::VariableSpecial => "variable.special",
                LineloftSyntaxToken::Variant => "variant",
            }
        )
    }
}

impl LineloftSyntaxToken {
    pub fn find_best_token_color_match<'a>(
        &self,
        token_colors: &'a [VsCodeTokenColor],
    ) -> Option<&'a VsCodeTokenColor> {
        let mut ranked_matches = IndexMap::new();

        for (ix, token_color) in token_colors.iter().enumerate() {
            if token_color.settings.foreground.is_none() {
                continue;
            }

            let Some(rank) = self.rank_match(token_color) else {
                continue;
            };

            if rank > 0 {
                ranked_matches.insert(ix, rank);
            }
        }

        ranked_matches
            .into_iter()
            .max_by_key(|(_, rank)| *rank)
            .map(|(ix, _)| &token_colors[ix])
    }

    fn rank_match(&self, token_color: &VsCodeTokenColor) -> Option<u32> {
        let candidate_scopes = match token_color.scope.as_ref()? {
            VsCodeTokenScope::One(scope) => vec![scope],
            VsCodeTokenScope::Many(scopes) => scopes.iter().collect(),
        }
        .iter()
        .flat_map(|scope| scope.split(',').map(|s| s.trim()))
        .collect::<Vec<_>>();

        let scopes_to_match = self.to_vscode();
        let number_of_scopes_to_match = scopes_to_match.len();

        let mut matches = 0;

        for (ix, scope) in scopes_to_match.into_iter().enumerate() {
            // Assign each entry a weight that is inversely proportional to its
            // position in the list.
            //
            // Entries towards the front are weighted higher than those towards the end.
            let weight = (number_of_scopes_to_match - ix) as u32;

            if candidate_scopes.contains(&scope) {
                matches += 1 + weight;
            }
        }

        Some(matches)
    }

    pub fn fallbacks(&self) -> &[Self] {
        match self {
            LineloftSyntaxToken::CommentDoc => &[LineloftSyntaxToken::Comment],
            LineloftSyntaxToken::Number => &[LineloftSyntaxToken::Constant],
            LineloftSyntaxToken::VariableSpecial => &[LineloftSyntaxToken::Variable],
            LineloftSyntaxToken::PunctuationBracket
            | LineloftSyntaxToken::PunctuationDelimiter
            | LineloftSyntaxToken::PunctuationListMarker
            | LineloftSyntaxToken::PunctuationSpecial => &[LineloftSyntaxToken::Punctuation],
            LineloftSyntaxToken::StringEscape
            | LineloftSyntaxToken::StringRegex
            | LineloftSyntaxToken::StringSpecial
            | LineloftSyntaxToken::StringSpecialSymbol => &[LineloftSyntaxToken::String],
            _ => &[],
        }
    }

    fn to_vscode(self) -> Vec<&'static str> {
        match self {
            LineloftSyntaxToken::Attribute => vec!["entity.other.attribute-name"],
            LineloftSyntaxToken::Boolean => vec!["constant.language"],
            LineloftSyntaxToken::Comment => vec!["comment"],
            LineloftSyntaxToken::CommentDoc => vec!["comment.block.documentation"],
            LineloftSyntaxToken::Constant => {
                vec!["constant", "constant.language", "constant.character"]
            }
            LineloftSyntaxToken::Constructor => {
                vec![
                    "entity.name.tag",
                    "entity.name.function.definition.special.constructor",
                ]
            }
            LineloftSyntaxToken::Embedded => vec!["meta.embedded"],
            LineloftSyntaxToken::Emphasis => vec!["markup.italic"],
            LineloftSyntaxToken::EmphasisStrong => vec![
                "markup.bold",
                "markup.italic markup.bold",
                "markup.bold markup.italic",
            ],
            LineloftSyntaxToken::Enum => vec!["support.type.enum"],
            LineloftSyntaxToken::Function => vec![
                "entity.function",
                "entity.name.function",
                "variable.function",
            ],
            LineloftSyntaxToken::Hint => vec![],
            LineloftSyntaxToken::Keyword => vec![
                "keyword",
                "keyword.other.fn.rust",
                "keyword.control",
                "keyword.control.fun",
                "keyword.control.class",
                "punctuation.accessor",
                "entity.name.tag",
            ],
            LineloftSyntaxToken::Label => vec![
                "label",
                "entity.name",
                "entity.name.import",
                "entity.name.package",
            ],
            LineloftSyntaxToken::LinkText => vec!["markup.underline.link", "string.other.link"],
            LineloftSyntaxToken::LinkUri => vec!["markup.underline.link", "string.other.link"],
            LineloftSyntaxToken::Number => vec!["constant.numeric", "number"],
            LineloftSyntaxToken::Operator => vec!["operator", "keyword.operator"],
            LineloftSyntaxToken::Predictive => vec![],
            LineloftSyntaxToken::Preproc => vec![
                "preproc",
                "meta.preprocessor",
                "punctuation.definition.preprocessor",
            ],
            LineloftSyntaxToken::Primary => vec![],
            LineloftSyntaxToken::Property => vec![
                "variable.member",
                "support.type.property-name",
                "variable.object.property",
                "variable.other.field",
            ],
            LineloftSyntaxToken::Punctuation => vec![
                "punctuation",
                "punctuation.section",
                "punctuation.accessor",
                "punctuation.separator",
                "punctuation.definition.tag",
            ],
            LineloftSyntaxToken::PunctuationBracket => vec![
                "punctuation.bracket",
                "punctuation.definition.tag.begin",
                "punctuation.definition.tag.end",
            ],
            LineloftSyntaxToken::PunctuationDelimiter => vec![
                "punctuation.delimiter",
                "punctuation.separator",
                "punctuation.terminator",
            ],
            LineloftSyntaxToken::PunctuationListMarker => {
                vec!["markup.list punctuation.definition.list.begin"]
            }
            LineloftSyntaxToken::PunctuationSpecial => vec!["punctuation.special"],
            LineloftSyntaxToken::String => vec!["string"],
            LineloftSyntaxToken::StringEscape => {
                vec!["string.escape", "constant.character", "constant.other"]
            }
            LineloftSyntaxToken::StringRegex => vec!["string.regex"],
            LineloftSyntaxToken::StringSpecial => vec!["string.special", "constant.other.symbol"],
            LineloftSyntaxToken::StringSpecialSymbol => {
                vec!["string.special.symbol", "constant.other.symbol"]
            }
            LineloftSyntaxToken::Tag => vec!["tag", "entity.name.tag", "meta.tag.sgml"],
            LineloftSyntaxToken::TextLiteral => vec!["text.literal", "string"],
            LineloftSyntaxToken::Title => vec!["title", "entity.name"],
            LineloftSyntaxToken::Type => vec![
                "entity.name.type",
                "entity.name.type.primitive",
                "entity.name.type.numeric",
                "keyword.type",
                "support.type",
                "support.type.primitive",
                "support.class",
            ],
            LineloftSyntaxToken::Variable => vec![
                "variable",
                "variable.language",
                "variable.member",
                "variable.parameter",
                "variable.parameter.function-call",
            ],
            LineloftSyntaxToken::VariableSpecial => vec![
                "variable.special",
                "variable.member",
                "variable.annotation",
                "variable.language",
            ],
            LineloftSyntaxToken::Variant => vec!["variant"],
        }
    }
}
