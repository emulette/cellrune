//! ENCODEURL percent-encodes text.

use std::fmt::Write as _;

use super::super::ast::Expr;
use super::super::eval::{Engine, EvalContext};
use super::super::value::{ErrorKind, Value};
use super::util::required_text;

/// ENCODEURL(text) keeps ASCII letters, digits, `-`, `.`, and `_`, and replaces each byte of any
/// other character in UTF-8 with `%` and two uppercase hexadecimal digits (Windows Excel
/// 16.0.20326). Excel for Mac has no ENCODEURL.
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
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_') {
            encoded.push(char::from(byte));
        } else {
            write!(encoded, "%{byte:02X}").expect("writing to String cannot fail");
        }
    }
    engine.bounded_text(encoded)
}
