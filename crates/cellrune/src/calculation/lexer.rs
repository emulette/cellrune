use super::CalculationLimitKind;
use super::ast::NumberLiteral;
use super::error::ParseErrorCode;
use super::excel_digits::fifteen_digit_literal;
use super::syntax::SourceSpan;
use super::value::ErrorKind;

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Number(NumberLiteral),
    Str(String),
    Ident(String),
    QuotedSheet(String),
    StructuredRef(String),
    ExternalWorkbook(String),
    ErrorLit(ErrorKind),
    Dollar,
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Semicolon,
    Colon,
    /// A range colon with trim dots: `.:` trims leading blanks, `:.` trailing ones, and `.:.`
    /// both, as `TRIMRANGE` does.
    TrimColon(TrimMode),
    Bang,
    At,
    Hash,
    Intersection,
    Amp,
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// Which blanks a trim reference trims, as `TRIMRANGE`'s mode 1, 2, or 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrimMode {
    Leading,
    Trailing,
    Both,
}

impl TrimMode {
    /// The `TRIMRANGE` mode for rows and columns.
    pub(crate) const fn mode(self) -> f64 {
        match self {
            Self::Leading => 1.0,
            Self::Trailing => 2.0,
            Self::Both => 3.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct SpannedToken {
    pub token: Token,
    pub span: SourceSpan,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct LexedFormula {
    pub tokens: Vec<SpannedToken>,
    pub trivia_spans: Vec<SourceSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexError {
    pub span: SourceSpan,
    pub code: ParseErrorCode,
    pub limit: Option<CalculationLimitKind>,
}

fn is_ident_start(character: char) -> bool {
    character.is_alphabetic() || matches!(character, '_' | '\\')
}

/// Whether a name continues with `character`: Excel (Mac Excel 16.115.2) lets a defined name or a
/// sheet name written without quotes hold letters, digits, `.`, `_`, `\`, `?`, and non-ASCII
/// characters after its first, and the lexer reads a space of any kind as the gap between tokens.
fn is_ident_continue(character: char) -> bool {
    character.is_alphanumeric()
        || matches!(character, '_' | '.' | '\\' | '?')
        || (!character.is_ascii() && !character.is_whitespace())
}

/// The character at byte `offset` of `input`, which is a character boundary or the end.
fn char_at(input: &str, offset: usize) -> Option<char> {
    input.get(offset..).and_then(|rest| rest.chars().next())
}

/// The byte `offset` of `input` holds the ASCII `byte`. Structural characters are ASCII, and no
/// byte of a longer UTF-8 character equals one, so a byte comparison finds them.
fn byte_is(input: &str, offset: usize, byte: u8) -> bool {
    input.as_bytes().get(offset) == Some(&byte)
}

fn error(start: usize, end: usize, code: ParseErrorCode) -> LexError {
    LexError {
        span: SourceSpan::new(start, end),
        code,
        limit: None,
    }
}

fn consume_balanced_brackets(input: &str, open: usize) -> Result<usize, LexError> {
    let bytes = input.as_bytes();
    let mut depth = 0_u32;
    let mut cursor = open;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'\'' if cursor + 1 < bytes.len() => {
                cursor += 1;
                cursor += char_at(input, cursor).map_or(1, char::len_utf8);
            }
            b'[' => {
                depth += 1;
                cursor += 1;
            }
            b']' => {
                depth = depth.saturating_sub(1);
                cursor += 1;
                if depth == 0 {
                    return Ok(cursor);
                }
            }
            _ => cursor += 1,
        }
    }
    Err(error(
        open,
        bytes.len(),
        ParseErrorCode::UnterminatedStructuredReference,
    ))
}

/// Skips the name characters from byte `cursor` and returns the offset after them.
fn skip_ident_continue(input: &str, mut cursor: usize) -> usize {
    while let Some(character) = char_at(input, cursor)
        && is_ident_continue(character)
    {
        cursor += character.len_utf8();
    }
    cursor
}

fn external_link_follows(input: &str, mut cursor: usize) -> bool {
    match char_at(input, cursor) {
        Some('!') => true,
        Some('\'') => {
            let bytes = input.as_bytes();
            cursor += 1;
            while cursor < bytes.len() {
                if bytes[cursor] == b'\'' {
                    if byte_is(input, cursor + 1, b'\'') {
                        cursor += 2;
                    } else {
                        cursor += 1;
                        break;
                    }
                } else {
                    cursor += 1;
                }
            }
            byte_is(input, cursor, b'!')
        }
        Some(character) if is_ident_start(character) => {
            cursor = skip_ident_continue(input, cursor);
            if byte_is(input, cursor, b':') {
                cursor += 1;
                let Some(first) = char_at(input, cursor) else {
                    return false;
                };
                if !is_ident_start(first) {
                    return false;
                }
                cursor = skip_ident_continue(input, cursor + first.len_utf8());
            }
            byte_is(input, cursor, b'!')
        }
        _ => false,
    }
}

fn may_end_reference(token: &Token) -> bool {
    matches!(
        token,
        Token::Ident(_)
            | Token::QuotedSheet(_)
            | Token::StructuredRef(_)
            | Token::Number(_)
            | Token::ErrorLit(ErrorKind::Ref)
            | Token::RParen
            | Token::Hash
    )
}

fn looks_like_cell_reference(ident: &str) -> bool {
    let letters_end = ident
        .char_indices()
        .find_map(|(offset, character)| (!character.is_ascii_alphabetic()).then_some(offset))
        .unwrap_or(ident.len());
    if letters_end == 0 || letters_end == ident.len() {
        return false;
    }
    let (column, row) = ident.split_at(letters_end);
    super::ast::column_number(column).is_some()
        && row
            .parse::<u32>()
            .is_ok_and(|row| row > 0 && row <= super::EXCEL_MAX_ROWS)
}

fn ends_whole_column_reference(tokens: &[SpannedToken]) -> bool {
    let Some(SpannedToken {
        token: Token::Ident(column),
        ..
    }) = tokens.last()
    else {
        return false;
    };
    if super::ast::column_number(column).is_none() {
        return false;
    }
    let mut cursor = tokens.len().saturating_sub(1);
    if cursor > 0 && tokens[cursor - 1].token == Token::Dollar {
        cursor -= 1;
    }
    cursor > 0 && tokens[cursor - 1].token == Token::Colon
}

/// Takes the dot off the end of the token before a trim colon, when that token is a reference end
/// that only reads as one without it: a cell or column such as `A1.` or a row such as `1.`.
fn drop_trailing_dot(previous: Option<&mut SpannedToken>, input: &str) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    let shortened = match &previous.token {
        Token::Ident(ident) => ident
            .strip_suffix('.')
            .filter(|stem| {
                !stem.is_empty()
                    && (looks_like_cell_reference(stem)
                        || super::ast::column_number(stem).is_some())
            })
            .map(|stem| Token::Ident(stem.to_owned())),
        Token::Number(_) => {
            let text = &input[previous.span.start..previous.span.end];
            text.strip_suffix('.')
                .filter(|stem| !stem.is_empty() && stem.bytes().all(|byte| byte.is_ascii_digit()))
                .map(fifteen_digit_literal)
                .and_then(|stem| stem.parse::<f64>().ok())
                .map(|value| Token::Number(NumberLiteral::new(value)))
        }
        _ => None,
    };
    let Some(token) = shortened else {
        return false;
    };
    previous.token = token;
    previous.span = SourceSpan::new(previous.span.start, previous.span.end - 1);
    true
}

fn may_start_reference(previous: &[SpannedToken], token: &Token) -> bool {
    let Some(previous_token) = previous.last().map(|token| &token.token) else {
        return false;
    };
    match token {
        Token::Ident(_)
        | Token::QuotedSheet(_)
        | Token::StructuredRef(_)
        | Token::ExternalWorkbook(_)
        | Token::Number(_)
        | Token::Dollar
        | Token::At
        | Token::ErrorLit(ErrorKind::Ref) => true,
        Token::LParen => {
            (match previous_token {
                Token::Ident(ident) => looks_like_cell_reference(ident),
                Token::Number(_) | Token::StructuredRef(_) | Token::RParen | Token::Hash => true,
                _ => false,
            }) || ends_whole_column_reference(previous)
        }
        _ => false,
    }
}

/// Lexes `input` into tokens with byte spans, walking it by byte offset.
pub(super) fn lex_spanned(input: &str, max_tokens: u64) -> Result<LexedFormula, LexError> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut trivia_spans = Vec::new();
    let mut index = 0_usize;

    macro_rules! push_token {
        ($token:expr, $start:expr, $end:expr $(,)?) => {
            tokens.push(SpannedToken {
                token: $token,
                span: SourceSpan::new($start, $end),
            })
        };
    }

    while let Some(current) = char_at(input, index) {
        let start = index;
        match current {
            character if character.is_whitespace() => {
                index += character.len_utf8();
                while let Some(next) = char_at(input, index)
                    && next.is_whitespace()
                {
                    index += next.len_utf8();
                }
                trivia_spans.push(SourceSpan::new(start, index));
            }
            '"' => {
                let mut text = String::new();
                index += 1;
                loop {
                    let Some(character) = char_at(input, index) else {
                        return Err(error(
                            start,
                            bytes.len(),
                            ParseErrorCode::UnterminatedString,
                        ));
                    };
                    if character == '"' {
                        if byte_is(input, index + 1, b'"') {
                            text.push('"');
                            index += 2;
                        } else {
                            index += 1;
                            break;
                        }
                    } else {
                        text.push(character);
                        index += character.len_utf8();
                    }
                }
                push_token!(Token::Str(text), start, index);
            }
            '\'' => {
                let mut name = String::new();
                index += 1;
                loop {
                    let Some(character) = char_at(input, index) else {
                        return Err(error(
                            start,
                            bytes.len(),
                            ParseErrorCode::UnterminatedSheetName,
                        ));
                    };
                    if character == '\'' {
                        if byte_is(input, index + 1, b'\'') {
                            name.push('\'');
                            index += 2;
                        } else {
                            index += 1;
                            break;
                        }
                    } else {
                        name.push(character);
                        index += character.len_utf8();
                    }
                }
                push_token!(Token::QuotedSheet(name), start, index);
            }
            '#' => {
                const ERROR_LITERALS: [&str; 10] = [
                    "#UNSUPPORTED!",
                    "#SPILL!",
                    "#DIV/0!",
                    "#VALUE!",
                    "#NAME?",
                    "#NULL!",
                    "#CALC!",
                    "#NUM!",
                    "#REF!",
                    "#N/A",
                ];
                let rest = &bytes[index..];
                if let Some(literal) = ERROR_LITERALS.iter().find(|literal| {
                    rest.get(..literal.len())
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(literal.as_bytes()))
                }) {
                    let kind = ErrorKind::parse(literal).expect("known error literal");
                    index += literal.len();
                    push_token!(Token::ErrorLit(kind), start, index);
                } else if char_at(input, index + 1).is_some_and(char::is_alphabetic) {
                    return Err(error(start, index + 1, ParseErrorCode::UnknownErrorLiteral));
                } else {
                    index += 1;
                    push_token!(Token::Hash, start, index);
                }
            }
            '0'..='9' | '.' => {
                let mut cursor = index;
                let mut seen_digit = false;
                let mut seen_dot = false;
                while let Some(&byte) = bytes.get(cursor) {
                    if byte.is_ascii_digit() {
                        seen_digit = true;
                        cursor += 1;
                    } else if byte == b'.' && !seen_dot {
                        seen_dot = true;
                        cursor += 1;
                    } else {
                        break;
                    }
                }
                if !seen_digit {
                    return Err(error(start, start + 1, ParseErrorCode::UnexpectedCharacter));
                }
                if matches!(bytes.get(cursor), Some(b'e' | b'E')) {
                    let mut exponent = cursor + 1;
                    if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
                        exponent += 1;
                    }
                    let digits = exponent;
                    while bytes.get(exponent).is_some_and(u8::is_ascii_digit) {
                        exponent += 1;
                    }
                    if exponent > digits {
                        cursor = exponent;
                    }
                }
                let literal = fifteen_digit_literal(&input[start..cursor]);
                let number = literal
                    .parse::<f64>()
                    .map_err(|_| error(start, cursor, ParseErrorCode::UnexpectedCharacter))?;
                index = cursor;
                push_token!(
                    if number.is_finite() {
                        Token::Number(NumberLiteral::new(number))
                    } else {
                        Token::ErrorLit(ErrorKind::Num)
                    },
                    start,
                    index,
                );
            }
            '[' => {
                let close = consume_balanced_brackets(input, index)?;
                let raw = input[index..close].to_owned();
                index = close;
                if external_link_follows(input, close) {
                    push_token!(Token::ExternalWorkbook(raw), start, index);
                } else {
                    push_token!(Token::StructuredRef(raw), start, index);
                }
            }
            character if is_ident_start(character) => {
                index = skip_ident_continue(input, index + character.len_utf8());
                if byte_is(input, index, b'[') {
                    let close = consume_balanced_brackets(input, index)?;
                    let raw = input[start..close].to_owned();
                    index = close;
                    push_token!(Token::StructuredRef(raw), start, index);
                } else {
                    let ident = input[start..index].to_owned();
                    push_token!(Token::Ident(ident), start, index);
                }
            }
            character => {
                let (token, width) = match character {
                    '$' => (Token::Dollar, 1),
                    '(' => (Token::LParen, 1),
                    ')' => (Token::RParen, 1),
                    '{' => (Token::LBrace, 1),
                    '}' => (Token::RBrace, 1),
                    ',' => (Token::Comma, 1),
                    ';' => (Token::Semicolon, 1),
                    ':' => {
                        // A dot that ends the reference before the colon, and one right after
                        // it, make a trim reference (Microsoft: `A1:.E10` is
                        // `TRIMRANGE(A1:E10,2,2)`).
                        let trailing = byte_is(input, index + 1, b'.')
                            && char_at(input, index + 2)
                                .is_some_and(|next| next.is_alphanumeric() || next == '$');
                        let leading = index > 0
                            && byte_is(input, index - 1, b'.')
                            && drop_trailing_dot(tokens.last_mut(), input);
                        let mode = match (leading, trailing) {
                            (true, true) => Some(TrimMode::Both),
                            (true, false) => Some(TrimMode::Leading),
                            (false, true) => Some(TrimMode::Trailing),
                            (false, false) => None,
                        };
                        match mode {
                            Some(mode) => {
                                let token_start = if leading { index - 1 } else { index };
                                let end = index + 1 + usize::from(trailing);
                                push_token!(Token::TrimColon(mode), token_start, end);
                                index = end;
                                continue;
                            }
                            None => (Token::Colon, 1),
                        }
                    }
                    '!' => (Token::Bang, 1),
                    '@' => (Token::At, 1),
                    '&' => (Token::Amp, 1),
                    '+' => (Token::Plus, 1),
                    '-' => (Token::Minus, 1),
                    '*' => (Token::Star, 1),
                    '/' => (Token::Slash, 1),
                    '^' => (Token::Caret, 1),
                    '%' => (Token::Percent, 1),
                    '=' => (Token::Eq, 1),
                    '<' if byte_is(input, index + 1, b'>') => (Token::Ne, 2),
                    '<' if byte_is(input, index + 1, b'=') => (Token::Le, 2),
                    '<' => (Token::Lt, 1),
                    '>' if byte_is(input, index + 1, b'=') => (Token::Ge, 2),
                    '>' => (Token::Gt, 1),
                    _ => {
                        return Err(error(
                            start,
                            start + character.len_utf8(),
                            ParseErrorCode::UnexpectedCharacter,
                        ));
                    }
                };
                index += width;
                push_token!(token, start, index);
            }
        }
        if tokens.len() as u64 > max_tokens {
            return Err(LexError {
                span: SourceSpan::empty(index),
                code: ParseErrorCode::UnexpectedToken,
                limit: Some(CalculationLimitKind::FormulaTokens),
            });
        }
    }

    let mut semantic: Vec<SpannedToken> = Vec::with_capacity(tokens.len());
    for token in tokens {
        if let Some(previous) = semantic.last()
            && previous.span.end < token.span.start
            && may_end_reference(&previous.token)
            && may_start_reference(&semantic, &token.token)
        {
            semantic.push(SpannedToken {
                token: Token::Intersection,
                span: SourceSpan::new(previous.span.end, token.span.start),
            });
        }
        semantic.push(token);
    }
    if semantic.len() as u64 > max_tokens {
        return Err(LexError {
            span: SourceSpan::empty(input.len()),
            code: ParseErrorCode::UnexpectedToken,
            limit: Some(CalculationLimitKind::FormulaTokens),
        });
    }
    Ok(LexedFormula {
        tokens: semantic,
        trivia_spans,
    })
}

#[cfg(test)]
mod tests {
    use super::{Token, lex_spanned};
    use crate::calculation::error::ParseErrorCode;
    use crate::calculation::syntax::SourceSpan;

    #[test]
    fn preserves_utf8_byte_spans_and_whitespace_trivia() {
        let lexed = lex_spanned("표[A]  B1", 100).expect("lexed");
        assert_eq!(lexed.tokens[0].span, SourceSpan::new(0, 6));
        assert_eq!(lexed.trivia_spans, [SourceSpan::new(6, 8)]);
        assert!(matches!(lexed.tokens[1].token, Token::Intersection));
    }

    #[test]
    fn walks_non_ascii_text_names_and_errors_on_character_boundaries() {
        let formula = "\"가\"\"나\"&'시트 1'!A1+이름 \u{3000}T['é]";
        let lexed = lex_spanned(formula, 100).expect("lexed");
        let tokens = lexed
            .tokens
            .iter()
            .map(|token| {
                (
                    token.token.clone(),
                    &formula[token.span.start..token.span.end],
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            tokens,
            [
                (Token::Str("가\"나".to_owned()), "\"가\"\"나\""),
                (Token::Amp, "&"),
                (Token::QuotedSheet("시트 1".to_owned()), "'시트 1'"),
                (Token::Bang, "!"),
                (Token::Ident("A1".to_owned()), "A1"),
                (Token::Plus, "+"),
                (Token::Ident("이름".to_owned()), "이름"),
                (Token::Intersection, " \u{3000}"),
                (Token::StructuredRef("T['é]".to_owned()), "T['é]"),
            ]
        );

        let error = lex_spanned("1+€", 100).expect_err("unexpected character");
        assert_eq!(error.code, ParseErrorCode::UnexpectedCharacter);
        assert_eq!(error.span, SourceSpan::new(2, 5));
        let error = lex_spanned("\"한", 100).expect_err("unterminated string");
        assert_eq!(error.span, SourceSpan::new(0, 4));
    }

    #[test]
    fn external_workbooks_are_typed_tokens() {
        for formula in ["[1]Sheet1!A1", "[Book.xlsx]Sheet1!A1", "[1]!Name"] {
            let lexed = lex_spanned(formula, 100).expect(formula);
            assert!(matches!(
                lexed.tokens.first().map(|token| &token.token),
                Some(Token::ExternalWorkbook(_))
            ));
        }
    }

    #[test]
    fn bracket_sweep_never_panics() {
        const ALPHABET: [char; 7] = ['[', ']', '\'', '!', 'a', '#', '@'];
        let mut inputs = vec![String::new()];
        for _ in 0..6 {
            let mut next = Vec::new();
            for input in &inputs {
                for character in ALPHABET {
                    let mut value = input.clone();
                    value.push(character);
                    next.push(value);
                }
            }
            for input in &next {
                if let Err(error) = lex_spanned(input, 64) {
                    assert!(!error.code.as_str().is_empty());
                }
                let _ = super::super::parser::parse_formula_with_limits(
                    input,
                    crate::calculation::CalculationLimits::default(),
                );
            }
            inputs = next;
        }
    }

    #[test]
    fn unterminated_utf8_token_reports_byte_span() {
        let error = lex_spanned("\"표", 100).expect_err("unterminated");
        assert_eq!(error.code, ParseErrorCode::UnterminatedString);
        assert_eq!(error.span, SourceSpan::new(0, 4));
    }
}
