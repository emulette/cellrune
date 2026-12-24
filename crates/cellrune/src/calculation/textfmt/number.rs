//! Digit layouts: decimal, scientific, and fraction.
//!
//! Decimal and scientific layouts round half away from zero, and a placeholder without a digit
//! shows `0` for `0`, a space for `?`, and nothing for `#`. Under Excel's rules they round the
//! number's fifteen-significant-digit decimal, so `TEXT(1.005,"0.00")` is `1.01`,
//! `TEXT(0.285,"0%")` is `29%`, and `TEXT(2^60,"0")` is `1152921504606850000` (Mac Excel 16.114);
//! otherwise they round the exact decimal of the binary value. As in Excel, a zero integer part
//! without a `0` placeholder shows nothing (`TEXT(0,"#")` is empty), the decimal point always shows
//! (`TEXT(1,"0.#")` is `1.`), and a negative number shows its minus sign only when a nonzero digit
//! shows (`TEXT(-0.001,"0.00")` is `0.00`).

use super::super::excel_digits::fifteen_significant_decimal;
use super::super::value::ErrorKind;
use super::lexer::{Placeholder, Token};

/// The first whole part a fraction layout cannot hold exactly.
const MAX_UNITS: f64 = 9.007_199_254_740_992e15;

/// Fraction denominators are searched up to this many digits.
const MAX_DENOMINATOR_DIGITS: usize = 4;

#[derive(Debug, Clone, PartialEq)]
enum Item {
    Literal(String),
    Placeholder(Placeholder),
    DecimalPoint,
    Comma,
    Percent,
    Exponent {
        uppercase: bool,
        always_signed: bool,
    },
    Slash,
}

/// Renders a section whose tokens contain digit placeholders or a decimal point; `decimal` rounds
/// by Excel's fifteen-digit rules.
pub(super) fn render(
    tokens: &[Token],
    value: f64,
    signed: bool,
    decimal: bool,
) -> Result<String, ErrorKind> {
    let items = tokens.iter().map(item).collect::<Result<Vec<_>, _>>()?;
    if items
        .iter()
        .any(|item| matches!(item, Item::Exponent { .. }))
    {
        return render_scientific(&items, value, signed, decimal);
    }
    let slash = fraction_slash(&items)?;
    // To Excel a slash before a digit is a fixed denominator (`TEXT(1,"0/2")` is `2/2`), and a
    // slash elsewhere beside digits, as in `#%/#`, is unmeasured.
    if items
        .iter()
        .enumerate()
        .any(|(index, item)| *item == Item::Slash && Some(index) != slash)
    {
        return Err(ErrorKind::Unsupported);
    }
    match slash {
        Some(slash) => render_fraction(&items, slash, value, signed),
        None => render_decimal(&items, value, signed, decimal),
    }
}

/// How letters beside digit placeholders read, by Mac Excel 16.114: date, time, era, and weekday
/// codes reject the whole code with `#VALUE!` (`0 d`, `0 g`, `0 bb`, `0 aaa`); other ASCII runs
/// and letters of other scripts show as written (`0 zz`, `0원`, `0 α`); accented Latin letters
/// are mixed (`0 ä` shows, `0 é` and `0 ñ` reject) and unsupported.
pub(super) fn letters_beside_digits(letter: char, count: usize) -> Result<(), ErrorKind> {
    match letter {
        'b' | 'd' | 'e' | 'g' | 'h' | 'm' | 's' | 'y' => Err(ErrorKind::Value),
        'a' if count >= 3 => Err(ErrorKind::Value),
        _ if letter.is_ascii() => Ok(()),
        '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}' => Err(ErrorKind::Unsupported),
        _ => Ok(()),
    }
}

/// Reads a token inside a digit layout; the format code has already rejected the letters Excel
/// does not show beside digits.
fn item(token: &Token) -> Result<Item, ErrorKind> {
    Ok(match token {
        Token::Literal(text) | Token::Letters { text, .. } => Item::Literal(text.clone()),
        Token::Skip => Item::Literal(" ".to_owned()),
        Token::Placeholder(placeholder) => Item::Placeholder(*placeholder),
        Token::DecimalPoint => Item::DecimalPoint,
        Token::Comma => Item::Comma,
        Token::Percent => Item::Percent,
        Token::Exponent {
            uppercase,
            always_signed,
        } => Item::Exponent {
            uppercase: *uppercase,
            always_signed: *always_signed,
        },
        Token::Slash => Item::Slash,
        _ => return Err(ErrorKind::Unsupported),
    })
}

/// Finds the slash of a fraction layout such as `# ?/?`, `??/??`, or `# ?/8`: a `/` after a digit
/// placeholder and before another or before a fixed denominator.
fn fraction_slash(items: &[Item]) -> Result<Option<usize>, ErrorKind> {
    let is_placeholder = |index: Option<usize>| {
        index
            .and_then(|index| items.get(index))
            .is_some_and(|item| matches!(item, Item::Placeholder(_)))
    };
    let mut found = None;
    for (index, item) in items.iter().enumerate() {
        if *item == Item::Slash
            && is_placeholder(index.checked_sub(1))
            && (is_placeholder(Some(index + 1)) || fixed_denominator(items, index).is_some())
            && found.replace(index).is_some()
        {
            return Err(ErrorKind::Unsupported);
        }
    }
    Ok(found)
}

/// The digits of a rounded magnitude, split at the decimal point.
struct Digits {
    integer: String,
    fraction: String,
    /// Whether any digit is nonzero.
    nonzero: bool,
}

/// Rounds `magnitude` times `10^shift` half away from zero at `decimals` places. With `decimal`,
/// the magnitude's fifteen-significant-digit decimal is rounded; otherwise the exact decimal of
/// its binary value is.
fn rounded_digits(magnitude: f64, shift: i32, decimals: usize, decimal: bool) -> Digits {
    let units = if decimal {
        decimal_units(magnitude, shift, decimals)
    } else {
        binary_units(magnitude, shift, decimals)
    };
    let padded = if units.len() <= decimals {
        format!("{}{units}", "0".repeat(decimals + 1 - units.len()))
    } else {
        units
    };
    let split = padded.len() - decimals;
    Digits {
        integer: padded[..split].to_owned(),
        fraction: padded[split..].to_owned(),
        nonzero: padded.bytes().any(|digit| digit != b'0'),
    }
}

/// The count of `10^-decimals` units in the fifteen-significant-digit decimal of `magnitude`
/// times `10^shift`, rounded half away from zero; digits past the fifteenth are zeros.
fn decimal_units(magnitude: f64, shift: i32, decimals: usize) -> String {
    if magnitude == 0.0 {
        return "0".to_owned();
    }
    let (significant, exponent) = fifteen_significant_decimal(magnitude);
    rounded_units(
        &significant,
        i64::from(exponent) + i64::from(shift),
        decimals,
    )
}

/// The count of `10^-decimals` units in the binary `magnitude` times `10^shift`, rounded half
/// away from zero from its exact decimal expansion.
fn binary_units(magnitude: f64, shift: i32, decimals: usize) -> String {
    if magnitude == 0.0 {
        return "0".to_owned();
    }
    let (significant, exponent) = exact_decimal(magnitude);
    rounded_units(
        &significant,
        i64::from(exponent) + i64::from(shift),
        decimals,
    )
}

/// The exact decimal digits of a nonzero finite magnitude, as ASCII, and the power of ten the
/// first one stands at; a double has at most 767 significant digits.
fn exact_decimal(magnitude: f64) -> (Vec<u8>, i32) {
    let text = format!("{magnitude:.766e}");
    let (mantissa, exponent) = text
        .split_once('e')
        .expect("scientific formatting writes an exponent");
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    (digits, exponent.parse().expect("formatted exponent"))
}

/// The power of ten of the first significant digit of a nonzero finite magnitude, as it rounds.
fn leading_power(magnitude: f64, decimal: bool) -> i32 {
    if decimal {
        fifteen_significant_decimal(magnitude).1
    } else {
        exact_decimal(magnitude).1
    }
}

/// The count of `10^-decimals` units in the decimal whose `significant` digits start at
/// `10^first_power`, rounded half away from zero.
fn rounded_units(significant: &[u8], first_power: i64, decimals: usize) -> String {
    let Ok(kept) = usize::try_from(first_power + 1 + i64::try_from(decimals).unwrap_or(i64::MAX))
    else {
        return "0".to_owned();
    };
    let mut units = Vec::with_capacity(kept + 1);
    units.extend_from_slice(&significant[..kept.min(significant.len())]);
    units.resize(kept, b'0');
    if significant.get(kept).is_some_and(|digit| *digit >= b'5') {
        match units.iter().rposition(|digit| *digit != b'9') {
            Some(position) => {
                units[position] += 1;
                units[position + 1..].fill(b'0');
            }
            None => {
                units.fill(b'0');
                units.insert(0, b'1');
            }
        }
    }
    if units.is_empty() {
        return "0".to_owned();
    }
    String::from_utf8(units).expect("ASCII digits")
}

/// What a placeholder without a digit shows.
fn empty_place(place: Placeholder) -> &'static str {
    match place {
        Placeholder::Zero => "0",
        Placeholder::Question => " ",
        Placeholder::Hash => "",
    }
}

/// The text of each decimal placeholder. The zeros that end the fraction are no digits, so
/// `TEXT(0.04,"0.0#0")` is `0.040` and `TEXT(5,"0.?0")` is `5. 0` (Windows Excel 16.0.20326).
fn fraction_slots(fraction: &str, places: &[Placeholder]) -> Vec<String> {
    let shown = fraction.trim_end_matches('0').len();
    fraction
        .chars()
        .zip(places)
        .enumerate()
        .map(|(index, (digit, place))| {
            if index < shown {
                digit.to_string()
            } else {
                empty_place(*place).to_owned()
            }
        })
        .collect()
}

/// Spreads integer digits over placeholders from the right; the first placeholder takes every
/// extra leading digit. With `grouping`, a comma follows the text at every third place from the
/// right, a space after the space of a `?`: `TEXT(1234567890,"0,0 000")` is `1,234,567, 890`, and
/// `TEXT(5,"0,###")` is `0,5` (Windows Excel 16.0.20326).
fn integer_slots(integer: &str, places: &[Placeholder], grouping: bool) -> Vec<String> {
    // A zero integer part has no digit of its own.
    let digits = if integer == "0" { "" } else { integer };
    places
        .iter()
        .enumerate()
        .map(|(offset, place)| {
            let lowest = places.len() - 1 - offset;
            let end = if offset == 0 {
                digits.len().max(lowest + 1)
            } else {
                lowest + 1
            };
            let mut slot = String::new();
            for position in (lowest..end).rev() {
                let shown = match digits.len().checked_sub(position + 1) {
                    Some(index) => &digits[index..=index],
                    None => empty_place(*place),
                };
                slot.push_str(shown);
                if grouping && position > 0 && position.is_multiple_of(3) {
                    slot.push_str(match shown {
                        "" => "",
                        " " => " ",
                        _ => ",",
                    });
                }
            }
            slot
        })
        .collect()
}

fn count(places: &[Placeholder], wanted: Placeholder) -> usize {
    places.iter().filter(|place| **place == wanted).count()
}

/// A digit layout whose commas are read.
struct Layout {
    /// The items without the commas that are codes.
    items: Vec<Item>,
    grouping: bool,
    /// How many commas each divide the number by 1,000.
    thousands: i32,
}

/// Reads each run of commas, as measured in Windows Excel 16.0.20326. A run after a literal or at
/// the start shows one comma (`TEXT(5,"x,,0")` is `x,5`). After a placeholder or a decimal point it
/// groups thousands before another integer placeholder, divides by 1,000 a comma right before the
/// decimal point or where no placeholder or decimal point follows, and has no effect otherwise:
/// `TEXT(1234567890,"0,## ##, ##")` is `1,234,56 7,8 90`.
fn read_commas(items: &[Item]) -> Layout {
    let is_code = |item: &Item| matches!(item, Item::Placeholder(_) | Item::DecimalPoint);
    let point = items
        .iter()
        .position(|item| *item == Item::DecimalPoint)
        .unwrap_or(items.len());
    let mut layout = Layout {
        items: Vec::with_capacity(items.len()),
        grouping: false,
        thousands: 0,
    };
    let mut index = 0;
    while let Some(item) = items.get(index) {
        if *item != Item::Comma {
            layout.items.push(item.clone());
            index += 1;
            continue;
        }
        let run = items[index..]
            .iter()
            .take_while(|item| **item == Item::Comma)
            .count();
        index += run;
        if !layout.items.last().is_some_and(is_code) {
            layout.items.push(Item::Literal(",".to_owned()));
        } else if matches!(items.get(index), Some(Item::Placeholder(_))) {
            layout.grouping |= index < point;
        } else if index == point || !items[index..].iter().any(is_code) {
            layout.thousands += run as i32;
        }
    }
    layout
}

fn render_decimal(
    items: &[Item],
    value: f64,
    signed: bool,
    decimal: bool,
) -> Result<String, ErrorKind> {
    let Layout {
        items,
        grouping,
        thousands,
    } = read_commas(items);
    // The first decimal point splits the digits, and later ones show as written.
    let boundary = items
        .iter()
        .position(|item| *item == Item::DecimalPoint)
        .unwrap_or(items.len());
    let placeholder_positions = |range: std::ops::Range<usize>| {
        range
            .filter(|index| matches!(items[*index], Item::Placeholder(_)))
            .collect::<Vec<_>>()
    };
    let integer_positions = placeholder_positions(0..boundary);
    let fraction_positions = placeholder_positions(boundary..items.len());
    let places_at = |positions: &[usize]| {
        positions
            .iter()
            .map(|index| match items[*index] {
                Item::Placeholder(placeholder) => placeholder,
                _ => unreachable!("positions index placeholders"),
            })
            .collect::<Vec<_>>()
    };
    let integer_places = places_at(&integer_positions);
    let fraction_places = places_at(&fraction_positions);

    let percents = items.iter().filter(|item| **item == Item::Percent).count();
    let shift = 2 * percents as i32 - 3 * thousands;
    let digits = rounded_digits(value.abs(), shift, fraction_places.len(), decimal);
    let fraction = fraction_slots(&digits.fraction, &fraction_places);
    let integer_slots = integer_slots(&digits.integer, &integer_places, grouping);

    let mut output = String::new();
    if signed && value < 0.0 && digits.nonzero {
        output.push('-');
    }
    let (mut integer_slot, mut fraction_slot) = (0, 0);
    for (index, current) in items.iter().enumerate() {
        match current {
            Item::Literal(text) => output.push_str(text),
            Item::Percent => output.push('%'),
            Item::Slash => output.push('/'),
            Item::Comma | Item::Exponent { .. } => {
                unreachable!("read_commas takes the commas, and an exponent has its own layout")
            }
            Item::DecimalPoint => {
                if index == boundary && integer_places.is_empty() && digits.integer != "0" {
                    output.push_str(&digits.integer);
                }
                output.push('.');
            }
            Item::Placeholder(_) if index < boundary => {
                output.push_str(&integer_slots[integer_slot]);
                integer_slot += 1;
            }
            Item::Placeholder(_) => {
                output.push_str(&fraction[fraction_slot]);
                fraction_slot += 1;
            }
        }
    }
    Ok(output)
}

/// The text `General` shows for a magnitude that has 11 characters of width, minus sign excluded,
/// as `TEXT(value,"@")` does in Windows Excel 16.0.20326: up to 11 integer digits and nine decimals
/// after a single one, or else scientific notation with a mantissa that fits. A number below 0.0001
/// shows decimals only when it needs no rounding (`0.00001234`, but `1.23456E-05`).
pub(super) fn general(magnitude: f64, decimal: bool) -> String {
    const MOST_DECIMALS: i32 = 9;
    const MOST_INTEGER_DIGITS: usize = 11;
    /// The power of ten from which a number shows rounded decimals.
    const ROUNDED_DECIMALS_FROM: i32 = -4;
    if magnitude == 0.0 {
        return "0".to_owned();
    }
    let join = |digits: &Digits| {
        let fraction = digits.fraction.trim_end_matches('0');
        let point = if fraction.is_empty() { "" } else { "." };
        format!("{}{point}{fraction}", digits.integer)
    };
    let power = leading_power(magnitude, decimal);
    if (-MOST_DECIMALS..MOST_INTEGER_DIGITS as i32).contains(&power) {
        let decimals = (MOST_DECIMALS - power.max(0)).max(0) as usize;
        let digits = rounded_digits(magnitude, 0, decimals, decimal);
        let exact = || {
            let (significant, power) = fifteen_significant_decimal(magnitude);
            let last = significant.iter().rposition(|digit| *digit != b'0');
            last.is_none_or(|last| last as i32 - power <= MOST_DECIMALS)
        };
        if digits.integer.len() <= MOST_INTEGER_DIGITS
            && (power >= ROUNDED_DECIMALS_FROM || exact())
        {
            return join(&digits);
        }
    }
    let mantissa_decimals = if power.abs() < 100 { 5 } else { 4 };
    let (mut digits, mut exponent) = (
        rounded_digits(magnitude, -power, mantissa_decimals, decimal),
        power,
    );
    if digits.integer.len() > 1 {
        digits.integer.truncate(1);
        exponent += 1;
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}E{sign}{:02}", join(&digits), exponent.unsigned_abs())
}

fn render_scientific(
    items: &[Item],
    value: f64,
    signed: bool,
    decimal: bool,
) -> Result<String, ErrorKind> {
    let exponent_index = items
        .iter()
        .position(|item| matches!(item, Item::Exponent { .. }))
        .expect("scientific layouts contain an exponent");
    let Item::Exponent {
        uppercase,
        always_signed,
    } = items[exponent_index]
    else {
        unreachable!("the position matched an exponent");
    };
    let (mantissa_items, exponent_items) = (&items[..exponent_index], &items[exponent_index + 1..]);
    let exponent_width = exponent_items
        .iter()
        .take_while(|item| matches!(item, Item::Placeholder(_)))
        .count();
    let exponent_places = exponent_items[..exponent_width]
        .iter()
        .map(|item| match item {
            Item::Placeholder(placeholder) => *placeholder,
            _ => unreachable!("taken while placeholders"),
        })
        .collect::<Vec<_>>();
    let suffix = &exponent_items[exponent_width..];
    if exponent_width == 0
        || exponent_places.contains(&Placeholder::Question)
        || !suffix.iter().all(|item| matches!(item, Item::Literal(_)))
    {
        return Err(ErrorKind::Unsupported);
    }
    let first = mantissa_items
        .iter()
        .position(|item| !matches!(item, Item::Literal(_)))
        .ok_or(ErrorKind::Unsupported)?;
    let (prefix, layout) = mantissa_items.split_at(first);
    let point = layout.iter().position(|item| *item == Item::DecimalPoint);
    let (integer_items, fraction_items) = match point {
        Some(point) => (&layout[..point], &layout[point + 1..]),
        None => (layout, &layout[layout.len()..]),
    };
    let places = |items: &[Item]| {
        items
            .iter()
            .map(|item| match item {
                Item::Placeholder(placeholder) => Ok(*placeholder),
                _ => Err(ErrorKind::Unsupported),
            })
            .collect::<Result<Vec<_>, _>>()
    };
    let integer_places = places(integer_items)?;
    let fraction_places = places(fraction_items)?;
    let step = match integer_places.len() {
        0 => return Err(ErrorKind::Unsupported),
        1 => 1,
        // `##0.0E+0` keeps the exponent a multiple of the integer placeholders.
        width if integer_places.contains(&Placeholder::Hash) => width as i32,
        _ => return Err(ErrorKind::Unsupported),
    };

    let magnitude = value.abs();
    if !magnitude.is_finite() {
        return Err(ErrorKind::Num);
    }
    let decimals = fraction_places.len();
    let (exponent, digits) = if magnitude == 0.0 {
        (0, rounded_digits(0.0, 0, decimals, decimal))
    } else {
        let mut exponent = leading_power(magnitude, decimal).div_euclid(step) * step;
        loop {
            let digits = rounded_digits(magnitude, -exponent, decimals, decimal);
            if digits.integer.len() > step as usize {
                exponent += step;
                continue;
            }
            break (exponent, digits);
        }
    };
    // How Excel shows a zero mantissa without a `0` placeholder, or a decimal point without a
    // shown decimal digit, has not been measured in scientific notation.
    if magnitude == 0.0 && !integer_places.contains(&Placeholder::Zero) {
        return Err(ErrorKind::Unsupported);
    }
    let integer = integer_slots(&digits.integer, &integer_places, false).concat();
    let fraction = fraction_slots(&digits.fraction, &fraction_places).concat();
    if point.is_some() && fraction.is_empty() {
        return Err(ErrorKind::Unsupported);
    }

    let mut output = String::new();
    if signed && value < 0.0 {
        output.push('-');
    }
    for item in prefix {
        if let Item::Literal(text) = item {
            output.push_str(text);
        }
    }
    output.push_str(&integer);
    if !fraction.is_empty() {
        output.push('.');
        output.push_str(&fraction);
    }
    output.push(if uppercase { 'E' } else { 'e' });
    if exponent < 0 {
        output.push('-');
    } else if always_signed {
        output.push('+');
    }
    let exponent_digits = exponent.unsigned_abs().to_string();
    for _ in exponent_digits.len()..count(&exponent_places, Placeholder::Zero) {
        output.push('0');
    }
    output.push_str(&exponent_digits);
    for item in suffix {
        if let Item::Literal(text) = item {
            output.push_str(text);
        }
    }
    Ok(output)
}

/// The denominator written after the slash at `slash`, such as the `8` of `# ?/8`, and the
/// number of items it spans: a nonzero digit, then digits or `0` placeholders.
fn fixed_denominator(items: &[Item], slash: usize) -> Option<(u64, usize)> {
    let digit = |item: &Item| match item {
        Item::Literal(text) if text.len() == 1 && text.as_bytes()[0].is_ascii_digit() => {
            Some(text.as_bytes()[0] - b'0')
        }
        Item::Placeholder(Placeholder::Zero) => Some(0),
        _ => None,
    };
    let digits = items[slash + 1..]
        .iter()
        .map_while(digit)
        .take(MAX_DENOMINATOR_DIGITS + 1)
        .collect::<Vec<_>>();
    if digits.first().is_none_or(|first| *first == 0) || digits.len() > MAX_DENOMINATOR_DIGITS {
        return None;
    }
    let denominator = digits
        .iter()
        .fold(0_u64, |value, digit| value * 10 + u64::from(*digit));
    Some((denominator, digits.len()))
}

/// Renders `# ?/?`-style layouts: an optional integer part, then the closest fraction whose
/// denominator has at most as many digits as its placeholders, or the nearest one with a fixed
/// denominator such as `# ?/8`.
fn render_fraction(
    items: &[Item],
    slash: usize,
    value: f64,
    signed: bool,
) -> Result<String, ErrorKind> {
    let run_start = |end: usize| {
        items[..end]
            .iter()
            .rposition(|item| !matches!(item, Item::Placeholder(_)))
            .map_or(0, |position| position + 1)
    };
    let numerator_start = run_start(slash);
    let fixed = fixed_denominator(items, slash);
    let denominator_end = match fixed {
        Some((_, digits)) => slash + 1 + digits,
        None => items[slash + 1..]
            .iter()
            .position(|item| !matches!(item, Item::Placeholder(_)))
            .map_or(items.len(), |position| slash + 1 + position),
    };
    let integer_end = items[..numerator_start]
        .iter()
        .rposition(|item| matches!(item, Item::Placeholder(_)))
        .map(|position| position + 1);
    let integer_start = integer_end.map(run_start);
    let literal_only = |range: &[Item]| range.iter().all(|item| matches!(item, Item::Literal(_)));
    let prefix_end = integer_start.unwrap_or(numerator_start);
    let separator = &items[integer_end.unwrap_or(numerator_start)..numerator_start];
    if !literal_only(&items[..prefix_end])
        || !literal_only(separator)
        || !literal_only(&items[denominator_end..])
    {
        return Err(ErrorKind::Unsupported);
    }
    let places = |range: &[Item]| {
        range
            .iter()
            .map(|item| match item {
                Item::Placeholder(placeholder) => *placeholder,
                _ => unreachable!("runs hold placeholders"),
            })
            .collect::<Vec<_>>()
    };
    let integer_places = integer_start
        .zip(integer_end)
        .map(|(start, end)| places(&items[start..end]));
    let numerator_places = places(&items[numerator_start..slash]);
    let denominator_places = match fixed {
        Some(_) => Vec::new(),
        None => places(&items[slash + 1..denominator_end]),
    };
    if fixed.is_none()
        && (denominator_places.len() > MAX_DENOMINATOR_DIGITS
            || denominator_places.contains(&Placeholder::Zero))
    {
        return Err(ErrorKind::Unsupported);
    }

    let magnitude = value.abs();
    if !magnitude.is_finite() || magnitude >= MAX_UNITS {
        return Err(ErrorKind::Num);
    }
    let (mut whole, part) = match integer_places {
        Some(_) => (magnitude.floor(), magnitude - magnitude.floor()),
        None => (0.0, magnitude),
    };
    // Mac Excel 16.115.2 rounds a fixed denominator's numerator to the nearest, a half up, and
    // never reduces it (`TEXT(3/16,"# ?/8")` is ` 2/8`).
    let (mut numerator, denominator) = match fixed {
        Some((denominator, _)) => ((part * denominator as f64).round() as u64, denominator),
        None => closest_fraction(part, 10_u64.pow(denominator_places.len() as u32) - 1),
    };
    if integer_places.is_some() && numerator == denominator {
        whole += 1.0;
        numerator = 0;
    }
    // Excel 16.114 shows a fraction that rounds to zero as spaces as wide as the fraction after
    // the whole part (`TEXT(1.999,"# ?/?")` is `2    `) and signs a negative number before an
    // empty whole part (`TEXT(-0.25,"# ?/?")` is `- 1/4`).
    // A zero fraction without a nonzero whole part or beside `#` or `0` placeholders, and a
    // negative number without a whole part, are unmeasured.
    //
    // With a fixed denominator, Mac Excel 16.115.2 shows a fraction rounding to zero beside a whole
    // part as the whole part, `0` included even for a `#` placeholder, and spaces
    // (`TEXT(0,"# ?/8")` is `0    `), and the numerator without a whole part (`TEXT(0,"?/8")` is
    // `0/8`, `TEXT(-0.125,"?/8")` is `-1/8`). Beside `#` or `0` numerator placeholders a zero
    // fraction shows irregularly (`TEXT(0,"# #/8")` is `0`, `TEXT(0,"# 0/8")` is `0/8`).
    let zero_fraction = numerator == 0;
    let only_question =
        |places: &[Placeholder]| places.iter().all(|place| *place == Placeholder::Question);
    let unmeasured = match fixed {
        Some(_) => zero_fraction && !only_question(&numerator_places),
        None => {
            (zero_fraction
                && (whole == 0.0
                    || !only_question(&numerator_places)
                    || !only_question(&denominator_places)))
                || (signed && value < 0.0 && integer_places.is_none())
        }
    };
    if unmeasured {
        return Err(ErrorKind::Unsupported);
    }
    let blank_fraction = zero_fraction && integer_places.is_some();
    let whole_digits = if whole == 0.0 && !blank_fraction {
        String::new()
    } else {
        (whole as u64).to_string()
    };

    let mut output = String::new();
    if signed && value < 0.0 {
        output.push('-');
    }
    push_literals(&items[..prefix_end], &mut output);
    if let Some(integer_places) = &integer_places {
        output.push_str(&padded_left(&whole_digits, integer_places));
    }
    push_literals(separator, &mut output);
    let denominator_width = fixed.map_or(denominator_places.len(), |(_, digits)| digits);
    if blank_fraction {
        output.push_str(&" ".repeat(numerator_places.len() + 1 + denominator_width));
    } else {
        output.push_str(&padded_left(&numerator.to_string(), &numerator_places));
        output.push('/');
        let denominator = denominator.to_string();
        output.push_str(&denominator);
        for place in denominator_places.iter().skip(denominator.len()) {
            if *place == Placeholder::Question {
                output.push(' ');
            }
        }
    }
    push_literals(&items[denominator_end..], &mut output);
    Ok(output)
}

fn push_literals(items: &[Item], output: &mut String) {
    for item in items {
        if let Item::Literal(text) = item {
            output.push_str(text);
        }
    }
}

/// Pads `digits` on the left to the placeholders: `0` adds a zero, `?` a space, `#` nothing.
fn padded_left(digits: &str, places: &[Placeholder]) -> String {
    let missing = places.len().saturating_sub(digits.chars().count());
    let mut output = String::new();
    for place in &places[..missing] {
        match place {
            Placeholder::Zero => output.push('0'),
            Placeholder::Question => output.push(' '),
            Placeholder::Hash => {}
        }
    }
    output.push_str(digits);
    output
}

/// The fraction closest to `value` with a denominator from 1 through `maximum_denominator`; a
/// tie keeps the smaller denominator.
fn closest_fraction(value: f64, maximum_denominator: u64) -> (u64, u64) {
    let mut best = (value.round() as u64, 1);
    let mut best_error = (value - value.round()).abs();
    for denominator in 2..=maximum_denominator {
        let numerator = (value * denominator as f64).round();
        let error = (value - numerator / denominator as f64).abs();
        if error < best_error {
            best = (numerator as u64, denominator);
            best_error = error;
        }
    }
    let divisor = greatest_common_divisor(best.0, best.1);
    (best.0 / divisor, best.1 / divisor)
}

fn greatest_common_divisor(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left.max(1)
}
