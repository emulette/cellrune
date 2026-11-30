//! ENCODEURL percent-encodes the characters Microsoft documents.

use std::fmt::Write as _;

use super::super::ast::Expr;
use super::super::eval::{Engine, EvalContext};
use super::super::value::{ErrorKind, Value};
use super::util::required_text;

/// ENCODEURL(text) keeps ASCII letters, digits, and `.`, and replaces the space and
/// `!#$%&'()*+,/:;=?@[]` with `%` and two uppercase hexadecimal digits. Microsoft documents that it
/// replaces "certain non-alphanumeric characters", and its example encodes `:`, `/`, and the space
/// and keeps `.`; workbooks Excel for Windows saved hold `%21%2A%27%28%29` for `!*'()` and `%XX`
/// for each of `;:@&=+$,/?#[]` and `%`. Excel for Mac has no ENCODEURL. How Excel encodes other
/// characters, such as `-`, `_`, `~`, and text outside ASCII, is not known, and percent-encoding
/// conventions disagree on them, so text with any other character is unsupported rather than
/// guessed.
pub(super) fn encode_url(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    let [argument] = args else {
        return Value::Error(ErrorKind::Value);
    };
    let text = match required_text(engine, context, argument) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'.' {
            encoded.push(char::from(byte));
        } else if matches!(
            byte,
            b' ' | b'!'
                | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'('
                | b')'
                | b'*'
                | b'+'
                | b','
                | b'/'
                | b':'
                | b';'
                | b'='
                | b'?'
                | b'@'
                | b'['
                | b']'
        ) {
            write!(encoded, "%{byte:02X}").expect("writing to String cannot fail");
        } else {
            return Value::Error(ErrorKind::Unsupported);
        }
    }
    engine.bounded_text(encoded)
}
