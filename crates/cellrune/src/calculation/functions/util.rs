use super::super::ArithmeticSemantics;
use super::super::ast::Expr;
use super::super::eval::{Engine, EvalContext, Selection};
use super::super::excel_digits::cancel_near_zero;
use super::super::limits::CalculationLimitKind;
use super::super::numeric_text::NumericText;
use super::super::runtime::{CellId, Rect};
use super::super::scope::ScopeValue;
use super::super::sheet_span::SheetSpanPolicy;
use super::super::value::{ErrorKind, Value, ValueRef};
use super::array_common::poll_cancellation_at;
use super::{DynamicFunction, Evaluator, function_evaluator, let_scope_value, selection_elements};

#[derive(Debug, Clone)]
pub(super) struct ArgumentValue {
    pub(super) value: Value,
    pub(super) from_collection: bool,
    pub(super) from_single_cell_reference: bool,
}

/// Where an argument collection puts the values it reads, in argument order.
pub(super) trait ArgumentSink {
    fn value(&mut self, value: Value, from_collection: bool, from_single_cell_reference: bool);

    /// A referenced cell's value, borrowed where it is stored.
    fn cell(&mut self, value: ValueRef<'_>, from_single_cell_reference: bool) {
        self.value(value.to_value(), true, from_single_cell_reference);
    }

    /// Says that a whole-column reference holds blank cells below those it gives, which only a
    /// function that counts blanks needs to know.
    fn blank_rows_below(&mut self) {}
}

impl ArgumentSink for Vec<ArgumentValue> {
    fn value(&mut self, value: Value, from_collection: bool, from_single_cell_reference: bool) {
        self.push(ArgumentValue {
            value,
            from_collection,
            from_single_cell_reference,
        });
    }
}

/// Visits argument values like [`collect_argument_values_with_policy`] collects them, giving each
/// to `sink` as it is read.
pub(super) fn visit_argument_values_with_policy(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    sheet_span_policy: SheetSpanPolicy,
    sink: &mut impl ArgumentSink,
) -> Result<(), ErrorKind> {
    visit_filtered_argument_values(
        engine,
        context,
        args,
        &mut 0,
        sheet_span_policy,
        &CellSelection {
            include: &include_every_cell,
        },
        sink,
    )
}

/// Which referenced cells become argument values.
struct CellSelection<'filter, F> {
    include: &'filter F,
}

fn include_every_cell(_: CellId) -> bool {
    true
}

pub(super) fn collect_argument_values(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Vec<ArgumentValue>, ErrorKind> {
    collect_argument_values_with_policy(engine, context, args, SheetSpanPolicy::Unsupported)
}

pub(super) fn collect_argument_values_with_policy(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    sheet_span_policy: SheetSpanPolicy,
) -> Result<Vec<ArgumentValue>, ErrorKind> {
    let mut visited_cells = 0_u64;
    collect_argument_values_with_counter_and_policy(
        engine,
        context,
        args,
        &mut visited_cells,
        sheet_span_policy,
    )
}

pub(super) fn collect_argument_values_with_counter(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    visited_cells: &mut u64,
) -> Result<Vec<ArgumentValue>, ErrorKind> {
    collect_argument_values_with_counter_and_policy(
        engine,
        context,
        args,
        visited_cells,
        SheetSpanPolicy::Unsupported,
    )
}

pub(super) fn collect_argument_values_with_counter_and_policy(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    visited_cells: &mut u64,
    sheet_span_policy: SheetSpanPolicy,
) -> Result<Vec<ArgumentValue>, ErrorKind> {
    collect_filtered_argument_values(
        engine,
        context,
        args,
        visited_cells,
        sheet_span_policy,
        &CellSelection {
            include: &include_every_cell,
        },
    )
}

/// Collects argument values like [`collect_argument_values_with_policy`], leaving out referenced
/// cells for which `include` returns false.
pub(super) fn collect_argument_values_including(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    sheet_span_policy: SheetSpanPolicy,
    include: &impl Fn(CellId) -> bool,
) -> Result<Vec<ArgumentValue>, ErrorKind> {
    let mut visited_cells = 0_u64;
    collect_filtered_argument_values(
        engine,
        context,
        args,
        &mut visited_cells,
        sheet_span_policy,
        &CellSelection { include },
    )
}

fn collect_filtered_argument_values(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    visited_cells: &mut u64,
    sheet_span_policy: SheetSpanPolicy,
    cells: &CellSelection<'_, impl Fn(CellId) -> bool>,
) -> Result<Vec<ArgumentValue>, ErrorKind> {
    let mut values = Vec::new();
    visit_filtered_argument_values(
        engine,
        context,
        args,
        visited_cells,
        sheet_span_policy,
        cells,
        &mut values,
    )?;
    Ok(values)
}

fn visit_filtered_argument_values(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    visited_cells: &mut u64,
    sheet_span_policy: SheetSpanPolicy,
    cells: &CellSelection<'_, impl Fn(CellId) -> bool>,
    sink: &mut impl ArgumentSink,
) -> Result<(), ErrorKind> {
    'arguments: for arg in args {
        // `IF` and `CHOOSE` that may return a reference evaluate their condition or index once:
        // the argument is the branch it selects, or the values an array of them selects.
        let (mut context, mut arg) = (context, arg);
        while let Some((branch_context, selection)) = engine.argument_selection(context, arg) {
            match selection {
                Ok(Selection::Branch(branch)) => (context, arg) = (branch_context, branch),
                Ok(Selection::Elements(selector)) => {
                    let array = selection_elements(engine, branch_context, arg, selector)?;
                    *visited_cells = visited_cells
                        .checked_add(array.data.len() as u64)
                        .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
                    engine.ensure_array_cells(*visited_cells)?;
                    let from_collection = !array.is_scalar();
                    for value in array.data {
                        sink.value(value, from_collection, false);
                    }
                    continue 'arguments;
                }
                Err(_) => break,
            }
        }
        if let Some(scoped) = collection_preserving_scope_value(engine, context, arg) {
            collect_scope_values(
                engine,
                context,
                scoped,
                visited_cells,
                sheet_span_policy,
                cells,
                sink,
            )?;
            continue;
        }
        let reference = if super::legacy::is_index_over_arrays(engine, context, arg) {
            Err(ErrorKind::Value)
        } else {
            engine.resolve_reference_value_expr(context, arg)
        };
        if let Ok(reference) = reference {
            if matches!(&reference, super::super::runtime::ReferenceValue::Empty) {
                return Err(ErrorKind::Ref);
            }
            if reference.has_sheet_span() {
                match sheet_span_policy {
                    SheetSpanPolicy::CollectAcrossSheets => {}
                    SheetSpanPolicy::ReturnExcelError(kind) => return Err(kind),
                    SheetSpanPolicy::Unsupported => return Err(ErrorKind::Unsupported),
                }
            }
            for rect in reference.rects() {
                collect_rect_values(engine, context, rect, visited_cells, cells, sink)?;
            }
        } else {
            let evaluated = engine.eval_array_evaluation(context, arg)?;
            let from_collection = !evaluated.array.is_scalar() || matches!(arg, Expr::Array(_));
            *visited_cells = visited_cells
                .checked_add(evaluated.array.data.len() as u64)
                .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
            engine.ensure_array_cells(*visited_cells)?;
            for value in evaluated.array.data {
                sink.value(value, from_collection, false);
            }
        }
    }
    Ok(())
}

fn collection_preserving_scope_value(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    expr: &Expr,
) -> Option<ScopeValue> {
    let context = context.enter(expr);
    crate::calculation::stack::grow(|| match expr {
        Expr::Paren(inner) => collection_preserving_scope_value(engine, context, inner),
        Expr::Array(_) | Expr::Name(_) | Expr::BuiltinCallable(_) => {
            Some(engine.eval_scope_value(context, expr))
        }
        Expr::Call { name, args }
            if context.binding(name).is_none()
                && engine
                    .resolve_name_expr_with_id_in_context(context, name)
                    .is_none()
                && function_evaluator(name) == Some(Evaluator::Dynamic(DynamicFunction::Let)) =>
        {
            Some(let_scope_value(engine, context, args))
        }
        _ => None,
    })
}

pub(super) fn collect_callable_argument_values(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[ScopeValue],
) -> Result<Vec<ArgumentValue>, ErrorKind> {
    let mut visited_cells = 0_u64;
    let mut values = Vec::new();
    for value in args {
        collect_scope_values(
            engine,
            context,
            value.clone(),
            &mut visited_cells,
            SheetSpanPolicy::CollectAcrossSheets,
            &CellSelection {
                include: &include_every_cell,
            },
            &mut values,
        )?;
    }
    Ok(values)
}

fn collect_scope_values(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    scoped: ScopeValue,
    visited_cells: &mut u64,
    sheet_span_policy: SheetSpanPolicy,
    cells: &CellSelection<'_, impl Fn(CellId) -> bool>,
    sink: &mut impl ArgumentSink,
) -> Result<(), ErrorKind> {
    match scoped {
        ScopeValue::Missing => {
            charge_array_cells(engine, visited_cells, 1)?;
            sink.value(Value::Blank, false, false);
        }
        ScopeValue::Scalar(evaluated) => {
            charge_array_cells(engine, visited_cells, 1)?;
            sink.value(evaluated.value, false, false);
        }
        ScopeValue::Array(evaluated) => {
            charge_array_cells(engine, visited_cells, evaluated.array.data.len() as u64)?;
            for value in evaluated.array.data.iter() {
                sink.cell(ValueRef::from(value), false);
            }
        }
        ScopeValue::Reference(reference) => {
            if matches!(&reference, super::super::runtime::ReferenceValue::Empty) {
                return Err(ErrorKind::Ref);
            }
            if reference.has_sheet_span() {
                match sheet_span_policy {
                    SheetSpanPolicy::CollectAcrossSheets => {}
                    SheetSpanPolicy::ReturnExcelError(kind) => return Err(kind),
                    SheetSpanPolicy::Unsupported => return Err(ErrorKind::Unsupported),
                }
            }
            for rect in reference.rects() {
                collect_rect_values(engine, context, rect, visited_cells, cells, sink)?;
            }
        }
        ScopeValue::Callable(_) => return Err(ErrorKind::Value),
    }
    Ok(())
}

fn charge_array_cells(
    engine: &Engine<'_>,
    visited_cells: &mut u64,
    cells: u64,
) -> Result<(), ErrorKind> {
    *visited_cells = visited_cells
        .checked_add(cells)
        .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
    engine.ensure_array_cells(*visited_cells)
}

fn collect_rect_values(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    rect: Rect,
    visited_cells: &mut u64,
    selection: &CellSelection<'_, impl Fn(CellId) -> bool>,
    sink: &mut impl ArgumentSink,
) -> Result<(), ErrorKind> {
    let rows = engine.operation_row_count([&rect]);
    if rows < rect.height() {
        sink.blank_rows_below();
    }
    if rows == 0 {
        return Ok(());
    }
    let cells = rows
        .checked_mul(rect.width())
        .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
    *visited_cells = visited_cells
        .checked_add(cells)
        .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
    engine.ensure_array_cells(*visited_cells)?;
    let populated_row_end = engine.populated_row_end(&rect);
    let mut stored = engine.rect_cells(
        &rect,
        populated_row_end.min(rect.row_start + (rows - 1) as u32),
    );
    let single_cell = rect.is_single_cell();
    // When the remaining budget holds every cell, the reads are charged together and the values
    // borrowed where they are stored; otherwise each read is charged as it happens, so the read
    // that reaches the limit fails as it always has.
    if engine.remaining_reference_cells(context) < cells {
        for row_offset in 0..rows as u32 {
            let row = rect.row_start + row_offset;
            for column in rect.col_start..=rect.col_end {
                let cell = (rect.sheet, row, column);
                if !(selection.include)(cell) {
                    continue;
                }
                let value = if row > populated_row_end {
                    engine.read_blank_reference_cell(context)?
                } else {
                    engine.read_stored_reference_cell(context, cell, stored.at(row, column))?
                };
                sink.value(value, true, single_cell);
            }
        }
        return Ok(());
    }
    let mut reads = 0_u64;
    for row_offset in 0..rows as u32 {
        let row = rect.row_start + row_offset;
        for column in rect.col_start..=rect.col_end {
            let cell = (rect.sheet, row, column);
            if !(selection.include)(cell) {
                continue;
            }
            poll_cancellation_at(context, reads)?;
            reads += 1;
            let value = if row > populated_row_end {
                ValueRef::Blank
            } else {
                engine.stored_cell_ref(cell, stored.at(row, column))
            };
            sink.cell(value, single_cell);
        }
    }
    engine.charge_reference_cells(context, reads)
}

pub(super) fn required_number(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    expr: &Expr,
) -> Result<f64, ErrorKind> {
    super::super::coerce::to_number(&engine.eval_scalar(context, expr), engine.numeric_text())
}

pub(super) fn required_text(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    expr: &Expr,
) -> Result<String, ErrorKind> {
    super::super::coerce::to_text(&engine.eval_scalar(context, expr))
}

/// The numbers `GCD`, `LCM`, and `MULTINOMIAL` take from their arguments, as Windows Excel
/// 16.0.20326 reads them: text anywhere reads as a number, and other text and logical values are
/// `#VALUE!`. A blank cell within a range is 0 (`LCM(A1:A3,4)` is 0 where `A2` is blank), while an
/// argument that is one blank cell is passed over, `#VALUE!` when there is no other.
pub(super) fn toolpak_integers(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Vec<f64>, ErrorKind> {
    struct Numbers {
        numeric_text: NumericText,
        result: Result<Vec<f64>, ErrorKind>,
    }

    impl ArgumentSink for Numbers {
        fn value(&mut self, value: Value, from_collection: bool, from_single_cell: bool) {
            let Ok(numbers) = &mut self.result else {
                return;
            };
            match value {
                Value::Blank if from_single_cell => {}
                Value::Blank if !from_collection => self.result = Err(ErrorKind::NA),
                Value::Logical(_) => self.result = Err(ErrorKind::Value),
                value => match super::super::coerce::to_number(&value, self.numeric_text) {
                    Ok(number) => numbers.push(number),
                    Err(kind) => self.result = Err(kind),
                },
            }
        }

        fn blank_rows_below(&mut self) {
            self.value(Value::Blank, true, false);
        }
    }

    let mut sink = Numbers {
        numeric_text: engine.numeric_text(),
        result: Ok(Vec::new()),
    };
    visit_argument_values_with_policy(
        engine,
        context,
        args,
        SheetSpanPolicy::Unsupported,
        &mut sink,
    )?;
    sink.result.and_then(|numbers| {
        if numbers.is_empty() {
            Err(ErrorKind::Value)
        } else {
            Ok(numbers)
        }
    })
}

/// The series `SERIESSUM` and `FVSCHEDULE` take, as Windows Excel 16.0.20326 reads it: blank cells
/// are left out, so a coefficient after one keeps the next power, and logical values and text are
/// `#VALUE!`, except that a single text value, typed or in one cell, reads as a number.
pub(super) fn toolpak_series(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    expr: &Expr,
) -> Result<Vec<f64>, ErrorKind> {
    let mut series = Vec::new();
    for item in collect_argument_values(engine, context, std::slice::from_ref(expr))? {
        match item.value {
            Value::Number(number) => series.push(number),
            Value::Text(text) if !item.from_collection || item.from_single_cell_reference => {
                series.push(
                    engine
                        .numeric_text()
                        .number(&text)
                        .ok_or(ErrorKind::Value)?,
                );
            }
            Value::Text(_) | Value::Logical(_) => return Err(ErrorKind::Value),
            Value::Error(kind) => return Err(kind),
            Value::Blank if item.from_collection => {}
            Value::Blank => return Err(ErrorKind::NA),
        }
    }
    Ok(series)
}

/// The values an `ARRAY`-mode argument holds, read by row-major position. A reference reads its
/// cells when asked, so a whole column holds every row and those past its populated end are blank.
pub(super) enum ArgumentCells {
    Reference(Vec<Rect>),
    Values(Vec<Value>),
}

impl ArgumentCells {
    pub(super) fn read(
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        expr: &Expr,
    ) -> Result<Self, ErrorKind> {
        let reference = if super::legacy::is_index_over_arrays(engine, context, expr) {
            Err(ErrorKind::Value)
        } else {
            engine.resolve_reference_value_expr(context, expr)
        };
        match reference {
            Ok(super::super::runtime::ReferenceValue::Empty) => Err(ErrorKind::Ref),
            Ok(reference) if reference.has_sheet_span() => Err(ErrorKind::Unsupported),
            Ok(reference) => Ok(Self::Reference(reference.rects().collect())),
            Err(kind) if kind.is_engine_issue() => Err(kind),
            Err(_) => Ok(Self::Values(engine.eval_array(context, expr)?.data)),
        }
    }

    /// Whether the argument references every row or every column of a sheet.
    pub(super) fn spans_whole_line(&self) -> bool {
        match self {
            Self::Reference(rects) => rects.iter().any(|rect| {
                (rect.row_start == 1 && rect.row_end == super::super::EXCEL_MAX_ROWS)
                    || (rect.col_start == 1 && rect.col_end == super::super::EXCEL_MAX_COLUMNS)
            }),
            Self::Values(_) => false,
        }
    }

    /// The number of values, at least one; `get` reads positions below it.
    pub(super) fn len(&self) -> u64 {
        match self {
            Self::Reference(rects) => rects.iter().map(|rect| rect.height() * rect.width()).sum(),
            Self::Values(values) => values.len() as u64,
        }
    }

    pub(super) fn get(
        &self,
        engine: &Engine<'_>,
        context: EvalContext<'_>,
        index: u64,
    ) -> Result<Value, ErrorKind> {
        match self {
            Self::Values(values) => usize::try_from(index)
                .ok()
                .and_then(|index| values.get(index))
                .cloned()
                .ok_or(ErrorKind::Ref),
            Self::Reference(rects) => {
                let mut index = index;
                for rect in rects {
                    let cells = rect.height() * rect.width();
                    if index < cells {
                        let row = rect.row_start + (index / rect.width()) as u32;
                        let col = rect.col_start + (index % rect.width()) as u32;
                        return engine.read_reference_cell(context, (rect.sheet, row, col));
                    }
                    index -= cells;
                }
                Err(ErrorKind::Ref)
            }
        }
    }
}

/// Whether Excel's fifteen-significant-digit rules apply: rounding reads a scaled quotient to
/// fifteen digits and comparison treats numbers that differ only past them as equal. Under
/// `ArithmeticSemantics::Ieee754` both use the binary values as they are.
pub(super) fn fifteen_digit_rules(engine: &Engine<'_>) -> bool {
    matches!(
        engine.arithmetic_semantics(),
        ArithmeticSemantics::ExcelNearZero
    )
}

/// Streaming total shared by every kernel that adds numbers up.
///
/// `Iterator::sum` for `f64` folds from `-0.0`, which makes an empty sum negative zero, while Excel
/// reports `0` for a sum over no numbers; the total here starts at `0.0`.
///
/// `SUM`, `AVERAGE`, `AVERAGEA`, `SUBTOTAL`, and `AGGREGATE` correct a total whose final addition
/// cancels to near zero, as the root of a formula does (see [`cancel_near_zero`]): Excel returns
/// `0` for `SUM(0.1,0.2,-0.3)` but keeps the residue of `SUM(0.1,0.2,-0.3,0)`, whose final addition
/// adds zero. The conditional aggregates, `SUMPRODUCT`, and `NPV` do not correct their totals.
pub(super) struct ExcelSum {
    correct_final_cancellation: bool,
    total: f64,
    final_addition: Option<(f64, f64)>,
}

impl ExcelSum {
    /// A total that is never corrected.
    pub(super) const fn plain() -> Self {
        Self {
            correct_final_cancellation: false,
            total: 0.0,
            final_addition: None,
        }
    }

    /// A total whose final addition is corrected under Excel's rules.
    pub(super) fn correcting_final_cancellation(engine: &Engine<'_>) -> Self {
        Self {
            correct_final_cancellation: fifteen_digit_rules(engine),
            ..Self::plain()
        }
    }

    pub(super) fn add(&mut self, value: f64) {
        self.final_addition = Some((self.total, value));
        self.total += value;
    }

    pub(super) fn total(&self) -> f64 {
        match self.final_addition {
            Some((before, value)) if self.correct_final_cancellation => {
                cancel_near_zero(before, value, self.total)
            }
            _ => self.total,
        }
    }
}

pub(super) fn excel_numeric_arguments(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Vec<f64>, ErrorKind> {
    excel_numeric_arguments_with_policy(engine, context, args, SheetSpanPolicy::Unsupported)
}

pub(super) fn excel_numeric_arguments_with_policy(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    sheet_span_policy: SheetSpanPolicy,
) -> Result<Vec<f64>, ErrorKind> {
    let mut visited_cells = 0_u64;
    excel_numbers(
        collect_filtered_argument_values(
            engine,
            context,
            args,
            &mut visited_cells,
            sheet_span_policy,
            &CellSelection {
                include: &include_every_cell,
            },
        )?,
        engine.numeric_text(),
    )
}

/// Converts collected values to numbers with the direct-argument coercion of Excel's numeric
/// statistics: text typed directly as an argument reads as `numeric_text` reads it, referenced
/// text and logical values are skipped, and errors propagate.
pub(super) fn excel_numbers(
    values: Vec<ArgumentValue>,
    numeric_text: NumericText,
) -> Result<Vec<f64>, ErrorKind> {
    let mut numbers = Vec::new();
    for ArgumentValue {
        value,
        from_collection,
        ..
    } in values
    {
        match value {
            Value::Number(number) => numbers.push(number),
            Value::Logical(logical) if !from_collection => {
                numbers.push(if logical { 1.0 } else { 0.0 });
            }
            Value::Text(text) if !from_collection => {
                numbers.push(numeric_text.number(&text).ok_or(ErrorKind::Value)?);
            }
            Value::Error(kind) => return Err(kind),
            Value::Blank | Value::Text(_) | Value::Logical(_) => {}
        }
    }
    Ok(numbers)
}
