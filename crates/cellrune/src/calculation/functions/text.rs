use super::super::ast::Expr;
use super::super::coerce::{to_logical, to_text};
use super::super::eval::{BoundedText, Engine, EvalContext};
use super::super::limits::CalculationLimitKind;
use super::super::value::{ErrorKind, Value, text_length};
use super::criteria_runtime::CriteriaRuntime;
use super::kernel::TextFunction;
use super::util::{ArgumentCells, collect_argument_values, required_number, required_text};

pub(super) fn call(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    function: TextFunction,
    args: &[Expr],
) -> Value {
    match function {
        TextFunction::Left => left(engine, context, args),
        TextFunction::Right => right(engine, context, args),
        TextFunction::Mid => mid(engine, context, args),
        TextFunction::Find => find(engine, context, args, true),
        TextFunction::Search => find(engine, context, args, false),
        TextFunction::Substitute => substitute(engine, context, args),
        TextFunction::Len => unary_text(
            engine,
            context,
            args,
            |text| text_length(text).to_string(),
            true,
        ),
        TextFunction::Trim => unary_text(engine, context, args, trim_excel, false),
        TextFunction::Upper => unary_text(engine, context, args, |text| text.to_uppercase(), false),
        TextFunction::Proper => unary_text(engine, context, args, proper, false),
        TextFunction::Exact => exact(engine, context, args),
        TextFunction::Replace => replace(engine, context, args),
        TextFunction::Rept => rept(engine, context, args),
        TextFunction::Concat => concat(engine, context, args),
        TextFunction::TextJoin => textjoin(engine, context, args),
        TextFunction::LenB
        | TextFunction::LeftB
        | TextFunction::RightB
        | TextFunction::MidB
        | TextFunction::FindB
        | TextFunction::SearchB
        | TextFunction::ReplaceB
        | TextFunction::Asc
        | TextFunction::Dbcs => super::text_double_byte::call(engine, context, function, args),
    }
}

fn right(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.is_empty() || args.len() > 2 {
        return Value::Error(ErrorKind::Value);
    }
    let text = match required_text(engine, context, &args[0]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    let count = match args.get(1) {
        Some(expr) => match required_number(engine, context, expr) {
            Ok(number) if number >= 0.0 => number.trunc() as usize,
            Ok(_) => return Value::Error(ErrorKind::Value),
            Err(kind) => return Value::Error(kind),
        },
        None => 1,
    };
    let character_count = text.chars().count();
    engine.bounded_text(
        text.chars()
            .skip(character_count.saturating_sub(count))
            .collect(),
    )
}

fn left(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.is_empty() || args.len() > 2 {
        return Value::Error(ErrorKind::Value);
    }
    let text = match required_text(engine, context, &args[0]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    let count = match args.get(1) {
        Some(expr) => match required_number(engine, context, expr) {
            Ok(number) if number >= 0.0 => number.trunc() as usize,
            Ok(_) => return Value::Error(ErrorKind::Value),
            Err(kind) => return Value::Error(kind),
        },
        None => 1,
    };
    engine.bounded_text(text.chars().take(count).collect())
}

fn mid(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() != 3 {
        return Value::Error(ErrorKind::Value);
    }
    let text = match required_text(engine, context, &args[0]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    let start = match required_number(engine, context, &args[1]) {
        Ok(number) if number >= 1.0 => number.trunc() as usize - 1,
        Ok(_) => return Value::Error(ErrorKind::Value),
        Err(kind) => return Value::Error(kind),
    };
    let count = match required_number(engine, context, &args[2]) {
        Ok(number) if number >= 0.0 => number.trunc() as usize,
        Ok(_) => return Value::Error(ErrorKind::Value),
        Err(kind) => return Value::Error(kind),
    };
    // Excel counts UTF-16 code units, so a start or end inside a surrogate pair splits it; the
    // half that is left becomes U+FFFD, one code unit as well.
    let units = text.encode_utf16().collect::<Vec<_>>();
    let start = start.min(units.len());
    let end = start.saturating_add(count).min(units.len());
    engine.bounded_text(String::from_utf16_lossy(&units[start..end]))
}

fn find(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    case_sensitive: bool,
) -> Value {
    if args.len() < 2 || args.len() > 3 {
        return Value::Error(ErrorKind::Value);
    }
    let needle = match required_text(engine, context, &args[0]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    let haystack = match required_text(engine, context, &args[1]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    if let Err(kind) = engine.ensure_text_length(text_length(&needle).max(text_length(&haystack))) {
        return Value::Error(kind);
    }
    let start = match args.get(2) {
        Some(expr) => match required_number(engine, context, expr) {
            Ok(number) if number >= 1.0 => number.trunc() as usize - 1,
            Ok(_) => return Value::Error(ErrorKind::Value),
            Err(kind) => return Value::Error(kind),
        },
        None => 0,
    };
    // Positions count UTF-16 code units, as Excel counts them.
    if start > text_length(&haystack) {
        return Value::Error(ErrorKind::Value);
    }
    // Empty text is found at the start, even inside a surrogate pair.
    if needle.is_empty() {
        return Value::Number((start + 1) as f64);
    }
    match find_from(
        engine,
        context,
        &needle,
        &haystack,
        character_at_unit(&haystack, start),
        case_sensitive,
    ) {
        Ok(index) => Value::Number((unit_of_character(&haystack, index) + 1) as f64),
        Err(kind) => Value::Error(kind),
    }
}

/// The index of the first character of `text` that starts at or after the UTF-16 code unit
/// `unit`.
fn character_at_unit(text: &str, unit: usize) -> usize {
    let mut units = 0;
    for (index, character) in text.chars().enumerate() {
        if units >= unit {
            return index;
        }
        units += character.len_utf16();
    }
    text.chars().count()
}

/// The UTF-16 code unit at which the character at `index` of `text` starts.
fn unit_of_character(text: &str, index: usize) -> usize {
    text.chars().take(index).map(char::len_utf16).sum()
}

/// Returns the zero-based character index where `needle` first occurs in `haystack` at or after
/// the character index `start`, as `FIND` (case-sensitive) or `SEARCH` (with wildcards) does.
pub(super) fn find_from(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    needle: &str,
    haystack: &str,
    start: usize,
    case_sensitive: bool,
) -> Result<usize, ErrorKind> {
    let (source, origins) = comparison_form(haystack, case_sensitive);
    let (target, _) = comparison_form(needle, case_sensitive);
    let source_length = haystack.chars().count();
    if start > source_length {
        return Err(ErrorKind::Value);
    }
    if target.is_empty() {
        return Ok(start);
    }
    if !case_sensitive && needle.contains(['?', '*', '~']) {
        return search_wildcard(engine, context, needle, haystack, start);
    }
    // `start` indexes the original text, and case folding may have changed the
    // character count before it, so translate it into the folded sequence.
    let folded_start = origins.partition_point(|origin| *origin < start);
    source[folded_start..]
        .windows(target.len())
        .position(|window| window == target)
        .map(|offset| origins[folded_start + offset])
        .ok_or(ErrorKind::Value)
}

/// SEARCH with `?`, `*`, or `~`: returns the first position from `start` where the pattern
/// matches a prefix of the remaining text.
fn search_wildcard(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    needle: &str,
    haystack: &str,
    start: usize,
) -> Result<usize, ErrorKind> {
    let mut criteria_runtime = CriteriaRuntime::new(engine, context);
    let mut pattern = criteria_runtime.compile_wildcard(needle)?;
    pattern.push_any_sequence();
    for (position, (byte, _)) in haystack.char_indices().enumerate().skip(start) {
        if criteria_runtime.wildcard_matches(&pattern, &haystack[byte..])? {
            return Ok(position);
        }
    }
    Err(ErrorKind::Value)
}

/// Returns the characters to compare and, for each of them, the index of the
/// original character it came from.
///
/// Case folding is applied one character at a time so that the mapping stays
/// exact. Folding the whole string at once can emit a different number of
/// characters than it consumed, for example `İ` lowercasing to `i` followed by a
/// combining dot, which would shift every position reported after it.
fn comparison_form(text: &str, case_sensitive: bool) -> (Vec<char>, Vec<usize>) {
    let mut characters = Vec::new();
    let mut origins = Vec::new();
    for (index, character) in text.chars().enumerate() {
        if case_sensitive {
            characters.push(character);
            origins.push(index);
        } else {
            for lowered in character.to_lowercase() {
                characters.push(lowered);
                origins.push(index);
            }
        }
    }
    (characters, origins)
}

fn substitute(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 3 || args.len() > 4 {
        return Value::Error(ErrorKind::Value);
    }
    let text = match required_text(engine, context, &args[0]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    let old = match required_text(engine, context, &args[1]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    let new = match required_text(engine, context, &args[2]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    if old.is_empty() {
        return engine.bounded_text(text);
    }
    let Some(instance_expr) = args.get(3) else {
        let replacements = text.matches(&old).count();
        let Some(output_length) = replacement_output_length(&text, &old, &new, replacements) else {
            return Value::Error(ErrorKind::ResourceLimit(CalculationLimitKind::TextLength));
        };
        if let Err(kind) = engine.ensure_text_length(output_length) {
            return Value::Error(kind);
        }
        return Value::Text(text.replace(&old, &new));
    };
    let instance = match required_number(engine, context, instance_expr) {
        Ok(number) if number >= 1.0 => number.trunc() as usize,
        Ok(_) => return Value::Error(ErrorKind::Value),
        Err(kind) => return Value::Error(kind),
    };
    let Some((start, _)) = text.match_indices(&old).nth(instance - 1) else {
        return engine.bounded_text(text);
    };
    let Some(output_length) = replacement_output_length(&text, &old, &new, 1) else {
        return Value::Error(ErrorKind::ResourceLimit(CalculationLimitKind::TextLength));
    };
    if let Err(kind) = engine.ensure_text_length(output_length) {
        return Value::Error(kind);
    }
    let mut result = text;
    result.replace_range(start..start + old.len(), &new);
    Value::Text(result)
}

/// The length, in UTF-16 code units, of `source` with `replacements` occurrences of `old` replaced
/// by `new`.
fn replacement_output_length(
    source: &str,
    old: &str,
    new: &str,
    replacements: usize,
) -> Option<usize> {
    text_length(source)
        .checked_sub(text_length(old).checked_mul(replacements)?)?
        .checked_add(text_length(new).checked_mul(replacements)?)
}

fn unary_text(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    operation: impl FnOnce(&str) -> String,
    numeric_result: bool,
) -> Value {
    if args.len() != 1 {
        return Value::Error(ErrorKind::Value);
    }
    match required_text(engine, context, &args[0]) {
        Ok(text) if numeric_result => operation(&text)
            .parse::<f64>()
            .map(Value::Number)
            .unwrap_or(Value::Error(ErrorKind::Value)),
        Ok(text) => engine.bounded_text(operation(&text)),
        Err(kind) => Value::Error(kind),
    }
}

fn trim_excel(text: &str) -> String {
    text.split(' ')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Capitalizes each letter that starts the text or follows a character other than a letter, a
/// digit included, and lowercases the other letters.
fn proper(text: &str) -> String {
    let mut capitalize = true;
    text.chars()
        .map(|character| {
            if character.is_alphabetic() {
                let mapped = if capitalize {
                    character.to_uppercase().collect::<String>()
                } else {
                    character.to_lowercase().collect::<String>()
                };
                capitalize = false;
                mapped
            } else {
                capitalize = true;
                character.to_string()
            }
        })
        .collect()
}

fn exact(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() != 2 {
        return Value::Error(ErrorKind::Value);
    }
    match (
        required_text(engine, context, &args[0]),
        required_text(engine, context, &args[1]),
    ) {
        (Ok(left), Ok(right)) => Value::Logical(left == right),
        (Err(kind), _) | (_, Err(kind)) => Value::Error(kind),
    }
}

fn replace(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() != 4 {
        return Value::Error(ErrorKind::Value);
    }
    let text = match required_text(engine, context, &args[0]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    let start = match required_number(engine, context, &args[1]) {
        Ok(number) if number >= 1.0 => number.trunc() as usize - 1,
        Ok(_) => return Value::Error(ErrorKind::Value),
        Err(kind) => return Value::Error(kind),
    };
    let count = match required_number(engine, context, &args[2]) {
        Ok(number) if number >= 0.0 => number.trunc() as usize,
        Ok(_) => return Value::Error(ErrorKind::Value),
        Err(kind) => return Value::Error(kind),
    };
    let replacement = match required_text(engine, context, &args[3]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    // Excel counts UTF-16 code units, so a start or end inside a surrogate pair splits it; the
    // half that is left becomes U+FFFD, one code unit as well (`REPLACE("😀abc",1,1,"x")`
    // is five units long).
    let units = text.encode_utf16().collect::<Vec<_>>();
    if start > units.len() {
        return Value::Error(ErrorKind::Value);
    }
    let end = start.saturating_add(count).min(units.len());
    let output_length = units.len() - (end - start) + text_length(&replacement);
    if let Err(kind) = engine.ensure_text_length(output_length) {
        return Value::Error(kind);
    }
    let mut output = Vec::with_capacity(output_length);
    output.extend_from_slice(&units[..start]);
    output.extend(replacement.encode_utf16());
    output.extend_from_slice(&units[end..]);
    Value::Text(String::from_utf16_lossy(&output))
}

/// Replaces `count` characters of `text` from the zero-based character index `start`, as
/// `REPLACE` does; a start past the end of the text is `#VALUE!`.
pub(super) fn replace_characters(
    engine: &Engine<'_>,
    text: String,
    start: usize,
    count: usize,
    replacement: &str,
) -> Value {
    let char_count = text.chars().count();
    if start > char_count {
        return Value::Error(ErrorKind::Value);
    }
    let end = start.saturating_add(count).min(char_count);
    let byte_start = text
        .char_indices()
        .nth(start)
        .map_or(text.len(), |(index, _)| index);
    let byte_end = text
        .char_indices()
        .nth(end)
        .map_or(text.len(), |(index, _)| index);
    let output_length = text_length(&text[..byte_start])
        + text_length(replacement)
        + text_length(&text[byte_end..]);
    if let Err(kind) = engine.ensure_text_length(output_length) {
        return Value::Error(kind);
    }
    let mut result = text;
    result.replace_range(byte_start..byte_end, replacement);
    Value::Text(result)
}

fn rept(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() != 2 {
        return Value::Error(ErrorKind::Value);
    }
    let text = match required_text(engine, context, &args[0]) {
        Ok(text) => text,
        Err(kind) => return Value::Error(kind),
    };
    let count = match required_number(engine, context, &args[1]) {
        Ok(number) if number >= 0.0 => number.trunc() as usize,
        Ok(_) => return Value::Error(ErrorKind::Value),
        Err(kind) => return Value::Error(kind),
    };
    let Some(output_length) = text_length(&text).checked_mul(count) else {
        return Value::Error(ErrorKind::Value);
    };
    if output_length > 32_767 {
        return Value::Error(ErrorKind::Value);
    }
    if let Err(kind) = engine.ensure_text_length(output_length) {
        return Value::Error(kind);
    }
    Value::Text(text.repeat(count))
}

fn concat(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    let values = match collect_argument_values(engine, context, args) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let mut result = BoundedText::default();
    for item in values {
        match to_text(&item.value) {
            Ok(text) => {
                if let Err(kind) = result.push(engine, &text) {
                    return Value::Error(kind);
                }
            }
            Err(kind) => return Value::Error(kind),
        }
    }
    Value::Text(result.into_string())
}

fn textjoin(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 3 {
        return Value::Error(ErrorKind::Value);
    }
    // A delimiter holding several values is used cyclically, one per join.
    let delimiters = match ArgumentCells::read(engine, context, &args[0]) {
        Ok(cells) => cells,
        Err(kind) => return Value::Error(kind),
    };
    let ignore_empty = match to_logical(&engine.eval_scalar(context, &args[1])) {
        Ok(logical) => logical,
        Err(kind) => return Value::Error(kind),
    };
    let values = match collect_argument_values(engine, context, &args[2..]) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let mut result = BoundedText::default();
    let mut parts = 0_u64;
    for item in values {
        match to_text(&item.value) {
            Ok(text) if ignore_empty && text.is_empty() => {}
            Ok(text) => {
                let delimiter = match parts.checked_sub(1) {
                    None => String::new(),
                    Some(joins) => match delimiters
                        .get(engine, context, joins % delimiters.len())
                        .and_then(|value| to_text(&value))
                    {
                        Ok(delimiter) => delimiter,
                        Err(kind) => return Value::Error(kind),
                    },
                };
                if let Err(kind) = result
                    .push(engine, &delimiter)
                    .and_then(|()| result.push(engine, &text))
                {
                    return Value::Error(kind);
                }
                parts += 1;
            }
            Err(kind) => return Value::Error(kind),
        }
    }
    Value::Text(result.into_string())
}
