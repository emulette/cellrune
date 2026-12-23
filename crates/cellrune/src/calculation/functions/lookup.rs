use super::kernel::LookupFunction;

use super::super::ast::Expr;
use super::super::coerce::{to_logical, to_number};
use super::super::eval::{Engine, EvalContext};
use super::super::runtime::{Array, Rect};
use super::super::value::{ErrorKind, Value, text_length};
use super::super::{EXCEL_MAX_COLUMNS, EXCEL_MAX_ROWS};
use super::descriptor::DynamicReferenceKind;
use super::elementwise::{Once, Pick};
use super::lookup_common::VectorView;
use super::lookup_search::{CellLine, Line, MatchMode, SearchMode};
use super::util::{required_number, required_text};
use super::xmatch::{parse_match_mode, parse_search_mode};

pub(super) fn call(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    function: LookupFunction,
    args: &[Expr],
) -> Value {
    match function {
        LookupFunction::Address => address(engine, context, args),
        LookupFunction::Column => column(engine, context, args),
        LookupFunction::Hyperlink => hyperlink(engine, context, args),
        LookupFunction::Lookup => lookup(engine, context, args),
        LookupFunction::VLookup => table_lookup(engine, context, args, false),
        LookupFunction::HLookup => table_lookup(engine, context, args, true),
        LookupFunction::XLookup => xlookup(engine, context, args),
        LookupFunction::Choose => choose(engine, context, args),
        LookupFunction::Rows => dimension(engine, context, args, true),
        LookupFunction::Columns => dimension(engine, context, args, false),
        LookupFunction::Row => row(engine, context, args),
        LookupFunction::Sheet => super::reference_introspection::sheet(engine, context, args),
        LookupFunction::Sheets => super::reference_introspection::sheets(engine, context, args),
        LookupFunction::XMatch => super::xmatch::xmatch(engine, context, args),
        LookupFunction::Offset | LookupFunction::Indirect => {
            let kind = match function {
                LookupFunction::Offset => DynamicReferenceKind::Offset,
                LookupFunction::Indirect => DynamicReferenceKind::Indirect,
                _ => unreachable!("only reference-returning lookup functions enter this branch"),
            };
            match engine.resolve_dynamic_rect(context, kind, args) {
                Ok(rect) if rect.is_single_cell() => engine
                    .read_reference_cell(context, (rect.sheet, rect.row_start, rect.col_start))
                    .unwrap_or_else(Value::Error),
                Ok(_) => Value::Error(ErrorKind::Unsupported),
                Err(kind) => Value::Error(kind),
            }
        }
    }
}

fn address(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 2 || args.len() > 5 {
        return Value::Error(ErrorKind::Value);
    }
    let row = match required_number(engine, context, &args[0]) {
        Ok(number) => number.trunc(),
        Err(kind) => return Value::Error(kind),
    };
    let column = match required_number(engine, context, &args[1]) {
        Ok(number) => number.trunc(),
        Err(kind) => return Value::Error(kind),
    };
    if row < 1.0
        || row > f64::from(EXCEL_MAX_ROWS)
        || column < 1.0
        || column > f64::from(EXCEL_MAX_COLUMNS)
    {
        return Value::Error(ErrorKind::Value);
    }
    let absolute = match args.get(2) {
        None | Some(Expr::Missing) => 1_i32,
        Some(expr) => match required_number(engine, context, expr) {
            Ok(number) => number.trunc() as i32,
            Err(kind) => return Value::Error(kind),
        },
    };
    if !(1..=4).contains(&absolute) {
        return Value::Error(ErrorKind::Value);
    }
    let a1 = match args.get(3) {
        None | Some(Expr::Missing) => true,
        Some(expr) => match to_logical(&engine.eval_scalar(context, expr)) {
            Ok(logical) => logical,
            Err(kind) => return Value::Error(kind),
        },
    };
    let sheet = match args.get(4) {
        None | Some(Expr::Missing) => None,
        Some(expr) => match required_text(engine, context, expr) {
            Ok(text) => Some(text),
            Err(kind) => return Value::Error(kind),
        },
    };
    let row = row as u32;
    let column = column as u32;
    let row_absolute = matches!(absolute, 1 | 2);
    let column_absolute = matches!(absolute, 1 | 3);
    let mut output = String::new();
    if let Some(sheet) = sheet {
        push_sheet_qualifier(&mut output, &sheet);
    }
    if a1 {
        if column_absolute {
            output.push('$');
        }
        output.push_str(&column_letters(column));
        if row_absolute {
            output.push('$');
        }
        output.push_str(&row.to_string());
    } else {
        output.push('R');
        if row_absolute {
            output.push_str(&row.to_string());
        } else {
            output.push('[');
            output.push_str(&row.to_string());
            output.push(']');
        }
        output.push('C');
        if column_absolute {
            output.push_str(&column.to_string());
        } else {
            output.push('[');
            output.push_str(&column.to_string());
            output.push(']');
        }
    }
    engine.bounded_text(output)
}

fn column(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.is_empty() {
        return Value::Number(f64::from(context.column()));
    }
    if args.len() != 1 {
        return Value::Error(ErrorKind::Value);
    }
    match engine.resolve_rect_expr(context, &args[0]) {
        Ok(rect) => Value::Number(f64::from(rect.col_start)),
        Err(kind) => Value::Error(kind),
    }
}

/// `COLUMN` in an array context: the column number of each column of its reference, in a row, as
/// Excel 16.115.2 reads `INDEX(COLUMN(A1:C1),1,2)` and `COLUMNS(COLUMN(A1:C1))`.
pub(super) fn column_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Array, ErrorKind> {
    let (start, end) = match args {
        [] => (context.column(), context.column()),
        [reference] => {
            let rect = engine.resolve_rect_expr(context, reference)?;
            (rect.col_start, rect.col_end)
        }
        _ => return Err(ErrorKind::Value),
    };
    let cols = end - start + 1;
    engine.ensure_array_cells(u64::from(cols))?;
    Ok(Array {
        rows: 1,
        cols,
        data: (start..=end)
            .map(|column| Value::Number(f64::from(column)))
            .collect(),
    })
}

fn hyperlink(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.is_empty() || args.len() > 2 {
        return Value::Error(ErrorKind::Value);
    }
    let location = match required_text(engine, context, &args[0]) {
        Ok(location) => location,
        Err(kind) => return Value::Error(kind),
    };
    match args.get(1) {
        None | Some(Expr::Missing) => engine.bounded_text(location),
        Some(friendly_name) => {
            let value = engine.eval_scalar(context, friendly_name);
            if let Value::Text(text) = &value
                && let Err(kind) = engine.ensure_text_length(text_length(text))
            {
                return Value::Error(kind);
            }
            value
        }
    }
}

fn lookup(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 2 || args.len() > 3 {
        return Value::Error(ErrorKind::Value);
    }
    let lookup_value = engine.eval_scalar(context, &args[0]);
    if let Value::Error(kind) = lookup_value {
        return Value::Error(kind);
    }
    lookup_result(engine, context, &lookup_value, args).unwrap_or_else(Value::Error)
}

/// The cells or values `LOOKUP` searches or returns from.
enum LookupSource {
    Rect(Rect),
    Array(Array),
}

impl LookupSource {
    fn read(engine: &Engine<'_>, context: EvalContext<'_>, expr: &Expr) -> Result<Self, ErrorKind> {
        match engine.written_reference_rect(context, expr) {
            Some(Ok(rect)) => Ok(Self::Rect(rect)),
            Some(Err(_)) | None => engine.eval_array(context, expr).map(Self::Array),
        }
    }

    fn rows_and_columns(&self) -> (u64, u64) {
        match self {
            Self::Rect(rect) => (rect.height(), rect.width()),
            Self::Array(array) => (array.rows.into(), array.cols.into()),
        }
    }
}

/// `LOOKUP` searches the first column of a source at least as tall as it is wide, else its first
/// row, and returns from the last column or row of it or from the result vector.
fn lookup_result(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    lookup: &Value,
    args: &[Expr],
) -> Result<Value, ErrorKind> {
    let source = LookupSource::read(engine, context, &args[1])?;
    let results = args
        .get(2)
        .map(|results| LookupSource::read(engine, context, results))
        .transpose()?;
    let (rows, columns) = source.rows_and_columns();
    let horizontal = columns > rows;
    let line = match &source {
        LookupSource::Rect(rect) => Line::Cells(CellLine::new(engine, *rect, horizontal)?),
        LookupSource::Array(array) => Line::Values(VectorView::first_line(array, horizontal)),
    };
    let (results, along_row) = match results {
        Some(results) => match results.rows_and_columns() {
            (1, _) => (results, true),
            (_, 1) => (results, false),
            _ => return Err(ErrorKind::NA),
        },
        None => (source_results(&source, horizontal), horizontal),
    };
    let offset = line.ascending(engine, context, lookup)?;
    let (rows, columns) = results.rows_and_columns();
    let length = if along_row { columns } else { rows };
    match results {
        // Excel reads on past a result reference shorter than the lookup vector, into cells the
        // formula does not depend on here.
        LookupSource::Rect(_) if u64::from(offset) >= length => Err(ErrorKind::Unsupported),
        LookupSource::Rect(rect) if along_row => engine.read_reference_cell(
            context,
            (rect.sheet, rect.row_start, rect.col_start + offset),
        ),
        LookupSource::Rect(rect) => engine.read_reference_cell(
            context,
            (rect.sheet, rect.row_start + offset, rect.col_start),
        ),
        LookupSource::Array(array) => array
            .data
            .get(offset as usize)
            .cloned()
            .ok_or(ErrorKind::NA),
    }
}

/// The last row of `source` when `horizontal`, else its last column.
fn source_results(source: &LookupSource, horizontal: bool) -> LookupSource {
    match source {
        LookupSource::Rect(rect) if horizontal => LookupSource::Rect(Rect {
            row_start: rect.row_end,
            whole_rows: false,
            ..*rect
        }),
        LookupSource::Rect(rect) => LookupSource::Rect(Rect {
            col_start: rect.col_end,
            ..*rect
        }),
        LookupSource::Array(array) => {
            let (rows, cols) = if horizontal {
                (1, array.cols)
            } else {
                (array.rows, 1)
            };
            let data = (0..rows.max(cols))
                .map(|offset| {
                    if horizontal {
                        array.at(array.rows - 1, offset)
                    } else {
                        array.at(offset, array.cols - 1)
                    }
                    .clone()
                })
                .collect();
            LookupSource::Array(Array { rows, cols, data })
        }
    }
}

fn column_letters(mut column: u32) -> String {
    let mut letters = Vec::new();
    while column > 0 {
        column -= 1;
        letters.push((b'A' + (column % 26) as u8) as char);
        column /= 26;
    }
    letters.into_iter().rev().collect()
}

/// Writes `sheet!` as Excel's `ADDRESS` does (Mac Excel 16.115.2): bare when the name could stand
/// bare in a formula, and quoted when it holds other characters or reads as a reference or a
/// logical value. A name after a `[workbook]` prefix is checked for its characters only, and an
/// empty name is written as nothing.
fn push_sheet_qualifier(output: &mut String, sheet: &str) {
    let workbook_prefixed = sheet
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .filter(|(workbook, _)| !workbook.is_empty())
        .map(|(_, name)| name);
    let bare = match workbook_prefixed {
        Some(name) => name.is_empty() || crate::defined_name::has_bare_name_characters(name),
        None => {
            sheet.is_empty()
                || (crate::defined_name::has_bare_name_characters(sheet)
                    && !crate::defined_name::reads_as_reference_or_logical(sheet))
        }
    };
    if !bare {
        output.push('\'');
        output.push_str(&sheet.replace('\'', "''"));
        output.push('\'');
    } else {
        output.push_str(sheet);
    }
    output.push('!');
}

fn xlookup(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    // A scalar caller receives the returned reference through implicit intersection, as Excel
    // applies it to a legacy formula, instead of the first cell of a multi-cell result.
    match xlookup_outcome(engine, context, args) {
        Ok(XLookupOutcome::Found(slice)) => engine
            .implicit_intersection_rect(context, slice)
            .and_then(|cell| {
                engine.read_reference_cell(context, (cell.sheet, cell.row_start, cell.col_start))
            })
            .unwrap_or_else(Value::Error),
        // An array result takes its first value, as a formula that is not an array formula takes
        // an array's.
        Ok(XLookupOutcome::FoundValues(values)) => values.data[0].clone(),
        Ok(XLookupOutcome::NotFound(value)) => value,
        Err(kind) => Value::Error(kind),
    }
}

/// `XLOOKUP` in an array context. A lookup value, match mode, or search mode that holds an array
/// looks up each element and returns one value for it; a result row or column per element is
/// unsupported, as Excel's nested arrays are not modeled.
pub(super) fn call_xlookup_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Array, ErrorKind> {
    let lifted = super::elementwise::lifted_positions(engine, context, args, [0, 4, 5].into_iter());
    // The arrays searched and returned and the other arguments are read once for every element.
    let once = super::elementwise::read_once(
        engine,
        context,
        args,
        &lifted,
        [
            (1, Once::Reference),
            (2, Once::Reference),
            (3, Once::Value),
            (4, Once::Value),
            (5, Once::Value),
        ]
        .into_iter(),
    );
    let lifting = super::elementwise::Lifting {
        lifted: &lifted,
        once: &once,
        only_several: true,
    };
    if !lifted.is_empty()
        && let Some(values) =
            super::elementwise::lift(engine, context, args, args, &lifting, |context, args, _| {
                match xlookup_outcome(engine, context, args) {
                    Ok(XLookupOutcome::Found(slice)) if slice.is_single_cell() => engine
                        .read_reference_cell(
                            context,
                            (slice.sheet, slice.row_start, slice.col_start),
                        )
                        .unwrap_or_else(Value::Error),
                    Ok(XLookupOutcome::FoundValues(values)) if values.is_scalar() => {
                        values.data[0].clone()
                    }
                    Ok(XLookupOutcome::Found(_) | XLookupOutcome::FoundValues(_)) => {
                        Value::Error(ErrorKind::Unsupported)
                    }
                    Ok(XLookupOutcome::NotFound(value)) => value,
                    Err(kind) => Value::Error(kind),
                }
            })?
    {
        return Ok(values);
    }
    match xlookup_outcome(engine, context, args)? {
        XLookupOutcome::Found(slice) => xlookup_return_array(engine, context, slice),
        XLookupOutcome::FoundValues(values) => Ok(values),
        XLookupOutcome::NotFound(value) => Ok(Array::scalar(value)),
    }
}

enum XLookupOutcome {
    Found(Rect),
    /// The row or column of a return array that is not a reference.
    FoundValues(Array),
    NotFound(Value),
}

/// The arrays `XLOOKUP` searches and returns from: references, or arrays of values when either is
/// not a reference.
enum XLookupArrays {
    Rects { lookup: Rect, result: Rect },
    Values { lookup: Array, result: Array },
}

fn xlookup_outcome(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<XLookupOutcome, ErrorKind> {
    if args.len() < 3 || args.len() > 6 {
        return Err(ErrorKind::Value);
    }
    let lookup = engine.eval_scalar(context, &args[0]);
    if let Value::Error(kind) = lookup {
        return Err(kind);
    }
    let arrays = match (
        engine.resolve_rect_expr(context, &args[1]),
        engine.resolve_rect_expr(context, &args[2]),
    ) {
        (Ok(lookup), Ok(result)) => XLookupArrays::Rects { lookup, result },
        (Err(kind), _) | (_, Err(kind)) if kind.is_engine_issue() => return Err(kind),
        _ => XLookupArrays::Values {
            lookup: engine.eval_array(context, &args[1])?,
            result: engine.eval_array(context, &args[2])?,
        },
    };
    let match_mode = parse_match_mode(engine, context, args.get(4))?;
    let search_mode = parse_search_mode(engine, context, args.get(5))?;
    let (lookup_rect, return_rect) = match arrays {
        XLookupArrays::Rects { lookup, result } => (lookup, result),
        XLookupArrays::Values {
            lookup: lookup_values,
            result,
        } => {
            let search = XLookupSearch {
                lookup: &lookup,
                match_mode,
                search_mode,
            };
            return xlookup_values(engine, context, args, &search, &lookup_values, &result);
        }
    };
    let orientation = xlookup_orientation(lookup_rect, return_rect)?;
    let horizontal = orientation == XLookupOrientation::Horizontal;
    let line = Line::Cells(CellLine::new(engine, lookup_rect, horizontal)?);
    let match_offset = line.xmatch(engine, context, &lookup, match_mode, search_mode, false);
    match match_offset {
        Ok(offset) => Ok(XLookupOutcome::Found(xlookup_return_slice(
            return_rect,
            orientation,
            offset,
        ))),
        Err(ErrorKind::NA) => Ok(XLookupOutcome::NotFound(match args.get(3) {
            None | Some(Expr::Missing) => Value::Error(ErrorKind::NA),
            Some(if_not_found) => engine.eval_scalar(context, if_not_found),
        })),
        Err(kind) => Err(kind),
    }
}

/// The value `XLOOKUP` looks for, and how.
struct XLookupSearch<'search> {
    lookup: &'search Value,
    match_mode: MatchMode,
    search_mode: SearchMode,
}

/// `XLOOKUP` over arrays of values, with the shape rules of references.
fn xlookup_values(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    search: &XLookupSearch<'_>,
    lookup_values: &Array,
    result: &Array,
) -> Result<XLookupOutcome, ErrorKind> {
    let shape = |array: &Array| Rect {
        sheet: 0,
        row_start: 1,
        col_start: 1,
        row_end: array.rows,
        col_end: array.cols,
        whole_rows: false,
    };
    let orientation = xlookup_orientation(shape(lookup_values), shape(result))?;
    let horizontal = orientation == XLookupOrientation::Horizontal;
    let found = Line::Values(VectorView::first_line(lookup_values, horizontal)).xmatch(
        engine,
        context,
        search.lookup,
        search.match_mode,
        search.search_mode,
        false,
    );
    match found {
        Ok(offset) => Ok(XLookupOutcome::FoundValues(match orientation {
            XLookupOrientation::Vertical => Array {
                rows: 1,
                cols: result.cols,
                data: (0..result.cols)
                    .map(|col| result.at(offset, col).clone())
                    .collect(),
            },
            XLookupOrientation::Horizontal => Array {
                rows: result.rows,
                cols: 1,
                data: (0..result.rows)
                    .map(|row| result.at(row, offset).clone())
                    .collect(),
            },
        })),
        Err(ErrorKind::NA) => Ok(XLookupOutcome::NotFound(match args.get(3) {
            None | Some(Expr::Missing) => Value::Error(ErrorKind::NA),
            Some(if_not_found) => engine.eval_scalar(context, if_not_found),
        })),
        Err(kind) => Err(kind),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum XLookupOrientation {
    Vertical,
    Horizontal,
}

fn xlookup_orientation(lookup: Rect, result: Rect) -> Result<XLookupOrientation, ErrorKind> {
    let vertical = lookup.width() == 1 && lookup.height() == result.height();
    let horizontal = lookup.height() == 1 && lookup.width() == result.width();
    match (vertical, horizontal) {
        (true, false) => Ok(XLookupOrientation::Vertical),
        (false, true) => Ok(XLookupOrientation::Horizontal),
        (true, true) => Ok(XLookupOrientation::Vertical),
        _ => Err(ErrorKind::Value),
    }
}

fn xlookup_return_slice(result: Rect, orientation: XLookupOrientation, offset: u32) -> Rect {
    match orientation {
        XLookupOrientation::Vertical => Rect {
            row_start: result.row_start + offset,
            row_end: result.row_start + offset,
            whole_rows: false,
            ..result
        },
        XLookupOrientation::Horizontal => Rect {
            col_start: result.col_start + offset,
            col_end: result.col_start + offset,
            ..result
        },
    }
}

fn xlookup_return_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    slice: Rect,
) -> Result<Array, ErrorKind> {
    let rows = u32::try_from(slice.height()).map_err(|_| ErrorKind::Num)?;
    let cols = u32::try_from(slice.width()).map_err(|_| ErrorKind::Num)?;
    let cells = u64::from(rows)
        .checked_mul(u64::from(cols))
        .ok_or(ErrorKind::Num)?;
    engine.ensure_array_cells(cells)?;
    engine.charge_function_iterations(context, cells)?;
    let mut data = Vec::with_capacity(usize::try_from(cells).map_err(|_| ErrorKind::Num)?);
    let mut stored = engine.rect_cells(&slice, slice.row_end);
    for index in 0..cells {
        if index % 256 == 0 {
            super::array_common::poll_cancellation(context)?;
        }
        let row =
            slice.row_start + u32::try_from(index / u64::from(cols)).map_err(|_| ErrorKind::Num)?;
        let col =
            slice.col_start + u32::try_from(index % u64::from(cols)).map_err(|_| ErrorKind::Num)?;
        data.push(engine.read_stored_reference_cell(
            context,
            (slice.sheet, row, col),
            stored.at(row, col),
        )?);
    }
    Ok(Array { rows, cols, data })
}

fn table_lookup(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    horizontal: bool,
) -> Value {
    if args.len() < 3 || args.len() > 4 {
        return Value::Error(ErrorKind::Value);
    }
    let lookup = engine.eval_scalar(context, &args[0]);
    if let Value::Error(kind) = lookup {
        return Value::Error(kind);
    }
    // A reference keeps its lookup index; an array constant or a computed array is searched as it
    // is (`VLOOKUP(2,{1,"a";2,"b"},2,FALSE)` is "b", Mac Excel 16.114).
    let table = match engine.resolve_rect_expr(context, &args[1]) {
        Ok(rect) => LookupTable::Rect(rect),
        Err(kind) if kind.is_engine_issue() => return Value::Error(kind),
        Err(_) => match engine.eval_array(context, &args[1]) {
            Ok(array) => LookupTable::Array(array),
            Err(kind) => return Value::Error(kind),
        },
    };
    let result_index = match required_number(engine, context, &args[2]) {
        Ok(number) => number.trunc(),
        Err(kind) => return Value::Error(kind),
    };
    let result_limit = match (&table, horizontal) {
        (LookupTable::Rect(rect), true) => rect.height(),
        (LookupTable::Rect(rect), false) => rect.width(),
        (LookupTable::Array(array), true) => u64::from(array.rows),
        (LookupTable::Array(array), false) => u64::from(array.cols),
    };
    // An index below 1 names no column or row, one past the table one outside it.
    if result_index < 1.0 {
        return Value::Error(ErrorKind::Value);
    }
    if result_index as u64 > result_limit {
        return Value::Error(ErrorKind::Ref);
    }
    let approximate = match args.get(3) {
        None | Some(Expr::Missing) => true,
        Some(expr) => match to_logical(&engine.eval_scalar(context, expr)) {
            Ok(logical) => logical,
            Err(kind) => return Value::Error(kind),
        },
    };
    let result_index = result_index as u32 - 1;
    let line = match &table {
        LookupTable::Rect(rect) => match CellLine::new(engine, *rect, horizontal) {
            Ok(line) => Line::Cells(line),
            Err(kind) => return Value::Error(kind),
        },
        LookupTable::Array(array) => Line::Values(VectorView::first_line(array, horizontal)),
    };
    let found = if approximate {
        line.ascending(engine, context, &lookup)
    } else {
        line.exact(engine, context, &lookup)
    };
    let (row, column) = match found {
        Ok(offset) if horizontal => (result_index, offset),
        Ok(offset) => (offset, result_index),
        Err(kind) => return Value::Error(kind),
    };
    match table {
        LookupTable::Rect(rect) => engine
            .read_reference_cell(
                context,
                (rect.sheet, rect.row_start + row, rect.col_start + column),
            )
            .unwrap_or_else(Value::Error),
        LookupTable::Array(array) => array.at(row, column).clone(),
    }
}

/// The table `VLOOKUP` and `HLOOKUP` search: a reference, or an array of values.
enum LookupTable {
    Rect(Rect),
    Array(Array),
}

fn choose(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 2 {
        return Value::Error(ErrorKind::Value);
    }
    let index = match required_number(engine, context, &args[0]) {
        Ok(number) => number.trunc(),
        Err(kind) => return Value::Error(kind),
    };
    if index < 1.0 || index as usize >= args.len() {
        return Value::Error(ErrorKind::Value);
    }
    engine.eval_scalar(context, &args[index as usize])
}

/// `CHOOSE` in an array context: an index that holds an array picks per element, and the picked
/// values are arrays (`CHOOSE(2,{1,2},{3,4})` is `{3,4}`, Mac Excel 16.114).
pub(super) fn choose_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Array, ErrorKind> {
    if args.len() < 2 {
        return Err(ErrorKind::Value);
    }
    let index = match engine.eval_array(context, &args[0]) {
        Ok(index) => index,
        Err(kind) if kind.is_engine_issue() => return Err(kind),
        Err(kind) => Array::scalar(Value::Error(kind)),
    };
    choose_array_over(engine, context, args, index)
}

/// `CHOOSE` in an array context over its index, already evaluated.
pub(super) fn choose_array_over(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    index: Array,
) -> Result<Array, ErrorKind> {
    if args.len() < 2 {
        return Err(ErrorKind::Value);
    }
    let numeric_text = engine.numeric_text();
    super::elementwise::select(engine, context, args, &[index], |elements| match to_number(
        elements[0],
        numeric_text,
    ) {
        Ok(index) if index >= 1.0 && (index.trunc() as usize) < args.len() => {
            Pick::Argument(index.trunc() as usize)
        }
        Ok(_) => Pick::Value(Value::Error(ErrorKind::Value)),
        Err(kind) => Pick::Value(Value::Error(kind)),
    })
}

fn dimension(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr], rows: bool) -> Value {
    if args.len() != 1 {
        return Value::Error(ErrorKind::Value);
    }
    let (height, width) = match engine.resolve_rect_expr(context, &args[0]) {
        Ok(rect) => (rect.height(), rect.width()),
        Err(kind) if kind.is_engine_issue() => return Value::Error(kind),
        // An array or a single value has its own dimensions: `ROWS({1;2;3})` is 3 and `ROWS(1)` is
        // 1 (Mac Excel 16.114).
        // An error value is the result, not one value of one row.
        Err(_) => match engine.eval_array(context, &args[0]) {
            Ok(array) if array.is_scalar() && matches!(array.data[0], Value::Error(_)) => {
                return array.data[0].clone();
            }
            Ok(array) => (u64::from(array.rows), u64::from(array.cols)),
            Err(kind) => return Value::Error(kind),
        },
    };
    Value::Number(if rows { height } else { width } as f64)
}

/// `ROW` in an array context: the row number of each row of its reference, in a column, as Excel
/// 16.115.2 reads `INDEX(ROW(A1:A3),2)` and `ROWS(ROW(A1:A3))`.
pub(super) fn row_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Array, ErrorKind> {
    let (start, end) = match args {
        [] => (context.row(), context.row()),
        [reference] => {
            let rect = engine.resolve_rect_expr(context, reference)?;
            (rect.row_start, rect.row_end)
        }
        _ => return Err(ErrorKind::Value),
    };
    let rows = end - start + 1;
    engine.ensure_array_cells(u64::from(rows))?;
    Ok(Array {
        rows,
        cols: 1,
        data: (start..=end)
            .map(|row| Value::Number(f64::from(row)))
            .collect(),
    })
}

fn row(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.is_empty() {
        return Value::Number(context.row() as f64);
    }
    if args.len() > 1 {
        return Value::Error(ErrorKind::Value);
    }
    match engine.resolve_rect_expr(context, &args[0]) {
        Ok(rect) => Value::Number(rect.row_start as f64),
        Err(kind) => Value::Error(kind),
    }
}
