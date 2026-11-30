//! The R1C1 reference text `INDIRECT(ref_text, FALSE)` reads, as Excel 16.115.2 reads it.

use super::{EXCEL_MAX_COLUMNS, EXCEL_MAX_ROWS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Area {
    Cell { row: u32, column: u32 },
    Rows(u32),
    Columns(u32),
}

/// Rewrites `text`, an R1C1 reference with an optional sheet prefix such as `Data!R[-1]C2:R3C`,
/// as an A1 reference, reading a relative row or column from `row` and `column`, the one-based
/// position of the formula cell. Returns `None` for text that is no R1C1 reference.
///
/// The text reads a cell (`R2C3`), whole rows (`R2`), or whole columns (`C3`), or a span of two
/// of one kind. A part without a number is the formula cell's row or column, and a bracketed
/// offset, which may be empty or signed, counts from it and wraps around the sheet's edge. A row
/// number or offset past the sheet, a sign without brackets, or a space before a part is no
/// reference; spaces after a part are.
pub(super) fn a1_reference(text: &str, row: u32, column: u32) -> Option<String> {
    let (sheet, reference) = match text.rfind('!') {
        Some(bang) => (&text[..=bang], &text[bang + 1..]),
        None => ("", text),
    };
    let mut parts = reference.split(':');
    let first = area(parts.next()?.trim_end_matches(' '), row, column)?;
    let second = match parts.next() {
        Some(part) => Some(area(part.trim_end_matches(' '), row, column)?),
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    let reference = match (first, second) {
        (area, None) => match area {
            Area::Cell { row, column } => cell(row, column),
            Area::Rows(row) => format!("${row}:${row}"),
            Area::Columns(column) => format!("${0}:${0}", column_name(column)),
        },
        (
            Area::Cell { row, column },
            Some(Area::Cell {
                row: end_row,
                column: end_column,
            }),
        ) => {
            format!("{}:{}", cell(row, column), cell(end_row, end_column))
        }
        (Area::Rows(start), Some(Area::Rows(end))) => format!("${start}:${end}"),
        (Area::Columns(start), Some(Area::Columns(end))) => {
            format!("${}:${}", column_name(start), column_name(end))
        }
        _ => return None,
    };
    Some(format!("{sheet}{reference}"))
}

fn area(text: &str, row: u32, column: u32) -> Option<Area> {
    let mut rest = text;
    let row = match rest.strip_prefix(['R', 'r']) {
        Some(after) => {
            let (value, after) = line(after, row, EXCEL_MAX_ROWS)?;
            rest = after;
            Some(value)
        }
        None => None,
    };
    let column = match rest.strip_prefix(['C', 'c']) {
        Some(after) => {
            let (value, after) = line(after, column, EXCEL_MAX_COLUMNS)?;
            rest = after;
            Some(value)
        }
        None => None,
    };
    if !rest.is_empty() {
        return None;
    }
    match (row, column) {
        (Some(row), Some(column)) => Some(Area::Cell { row, column }),
        (Some(row), None) => Some(Area::Rows(row)),
        (None, Some(column)) => Some(Area::Columns(column)),
        (None, None) => None,
    }
}

/// Reads the number or bracketed offset after `R` or `C`, returning the line it names and the
/// text after it.
fn line(text: &str, current: u32, count: u32) -> Option<(u32, &str)> {
    if let Some(after) = text.strip_prefix('[') {
        let close = after.find(']')?;
        let offset = &after[..close];
        let offset = match offset.strip_prefix('+') {
            Some(unsigned) if !unsigned.starts_with(['+', '-']) => unsigned,
            _ => offset,
        };
        let offset = if offset.is_empty() {
            0
        } else if offset
            .bytes()
            .skip(usize::from(offset.starts_with('-')))
            .all(|byte| byte.is_ascii_digit())
        {
            offset.parse::<i64>().ok()?
        } else {
            return None;
        };
        if offset.unsigned_abs() >= u64::from(count) {
            return None;
        }
        let line = (i64::from(current) - 1 + offset).rem_euclid(i64::from(count)) + 1;
        return Some((u32::try_from(line).ok()?, &after[close + 1..]));
    }
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return Some((current, text));
    }
    let line = text[..digits].parse::<u64>().ok()?;
    if line == 0 || line > u64::from(count) {
        return None;
    }
    Some((u32::try_from(line).ok()?, &text[digits..]))
}

fn cell(row: u32, column: u32) -> String {
    format!("${}${row}", column_name(column))
}

fn column_name(column: u32) -> String {
    let mut name = Vec::new();
    let mut remaining = column;
    while remaining > 0 {
        let digit = (remaining - 1) % 26;
        name.push(b'A' + digit as u8);
        remaining = (remaining - 1) / 26;
    }
    name.reverse();
    String::from_utf8(name).expect("column letters are ASCII")
}

#[cfg(test)]
mod tests {
    use super::a1_reference;

    #[test]
    fn reads_r1c1_text_as_excel_does() {
        // Formula cell D6, as in the Excel 16.115.2 measurements.
        let read = |text: &str| a1_reference(text, 6, 4);
        for (text, expected) in [
            ("R2C2", "$B$2"),
            ("r2c2", "$B$2"),
            ("R01C01", "$A$1"),
            ("R[-1]C", "$D$5"),
            ("R[+1]C[-3]", "$A$7"),
            ("R[]C[-0]", "$D$6"),
            ("RC", "$D$6"),
            ("R2C", "$D$2"),
            ("R1C1:R2C3", "$A$1:$C$2"),
            ("R3C3:R1C1", "$C$3:$A$1"),
            ("R1C1:R[-3]C[-2]", "$A$1:$B$3"),
            ("R2", "$2:$2"),
            ("R", "$6:$6"),
            ("R1:R2", "$1:$2"),
            ("C1", "$A:$A"),
            ("C", "$D:$D"),
            ("C1:C2", "$A:$B"),
            ("C[16380]", "$XFD:$XFD"),
            ("R2C2 ", "$B$2"),
            ("R1C1 :R2C2", "$A$1:$B$2"),
            ("S2!R1C1", "S2!$A$1"),
            ("'a!b'!R1C1:R1C2", "'a!b'!$A$1:$B$1"),
            ("R1048576C16384", "$XFD$1048576"),
            // A relative line past the sheet's edge wraps around it.
            ("R[-10]C", "$D$1048572"),
            ("R[1048570]C", "$D$1048576"),
            ("R[-1048575]C", "$D$7"),
            ("RC[-5]", "$XFC$6"),
        ] {
            assert_eq!(read(text).as_deref(), Some(expected), "{text}");
        }
        for text in [
            " R2C2",
            "A1",
            "R0C1",
            "R1048577C1",
            "R1C16385",
            "R+1C1",
            "R[1048576]C",
            "RC[16384]",
            "R[2000000]C",
            "R1C1:R2",
            "R1C1:R1C1:R2C2",
            "R1C1x",
            "R1 C1",
            "R1C1:B2",
            "R[1",
            "R[--1]C",
            "Rate",
            "",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
