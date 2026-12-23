use super::super::ast::Expr;
use super::super::criteria::CompiledCriteria;
use super::super::eval::{Engine, EvalContext};
use super::super::numeric_text::NumericText;
use super::super::runtime::Rect;
use super::super::scope::ScopeValue;
use super::super::sheet_span::SheetSpanPolicy;
use super::super::value::{ErrorKind, Value, ValueRef};
use super::criteria_index::{IndexedMatches, group_sum, indexed_matches};
use super::criteria_runtime::{ConditionalScanBound, CriteriaRuntime};
use super::kernel::AggregateFunction;
use super::moments::VarianceKind;
use super::normalize_name;
use super::statistical::variance_value;
use super::util::{
    ArgumentSink, ArgumentValue, ExcelSum, collect_argument_values_including,
    collect_argument_values_with_policy, collect_callable_argument_values, excel_numbers,
    required_number, visit_argument_values_with_policy,
};

pub(super) fn call(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    function: AggregateFunction,
    args: &[Expr],
) -> Value {
    match function {
        AggregateFunction::Sum => aggregate_numbers(engine, context, args, Aggregate::Sum),
        AggregateFunction::Average => aggregate_numbers(engine, context, args, Aggregate::Average),
        AggregateFunction::Min => aggregate_numbers(engine, context, args, Aggregate::Min),
        AggregateFunction::Max => aggregate_numbers(engine, context, args, Aggregate::Max),
        AggregateFunction::Product => aggregate_numbers(engine, context, args, Aggregate::Product),
        AggregateFunction::Count => count_numbers(engine, context, args),
        AggregateFunction::CountA => count_nonblank(engine, context, args),
        AggregateFunction::CountBlank => count_blank(engine, context, args),
        AggregateFunction::Subtotal => subtotal(engine, context, args),
        AggregateFunction::Aggregate => super::aggregate_function::aggregate(engine, context, args),
        AggregateFunction::SumIf => {
            conditional_aggregate(engine, context, args, ConditionalAggregate::SumIf)
        }
        AggregateFunction::SumIfs => {
            conditional_aggregate(engine, context, args, ConditionalAggregate::SumIfs)
        }
        AggregateFunction::AverageIf => {
            conditional_aggregate(engine, context, args, ConditionalAggregate::AverageIf)
        }
        AggregateFunction::AverageIfs => {
            conditional_aggregate(engine, context, args, ConditionalAggregate::AverageIfs)
        }
    }
}

pub(super) fn call_scope_values(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    function: AggregateFunction,
    args: &[ScopeValue],
) -> Value {
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    let values = match collect_callable_argument_values(engine, context, args) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    match function {
        AggregateFunction::Sum => aggregate_collected(engine, values, Aggregate::Sum),
        AggregateFunction::Average => aggregate_collected(engine, values, Aggregate::Average),
        AggregateFunction::Min => aggregate_collected(engine, values, Aggregate::Min),
        AggregateFunction::Max => aggregate_collected(engine, values, Aggregate::Max),
        AggregateFunction::Product => aggregate_collected(engine, values, Aggregate::Product),
        AggregateFunction::Count => count_collected(values, engine.numeric_text()),
        AggregateFunction::CountA => count_nonblank_collected(&values),
        AggregateFunction::CountBlank
        | AggregateFunction::Aggregate
        | AggregateFunction::Subtotal
        | AggregateFunction::SumIf
        | AggregateFunction::SumIfs
        | AggregateFunction::AverageIf
        | AggregateFunction::AverageIfs => {
            unreachable!("non-callable aggregate was stored as BuiltinCallable")
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Aggregate {
    Sum,
    Average,
    Min,
    Max,
    Product,
}

fn aggregate_numbers(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    aggregate: Aggregate,
) -> Value {
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    let mut folded = NumberFold::new(engine, aggregate);
    match visit_argument_values_with_policy(
        engine,
        context,
        args,
        SheetSpanPolicy::CollectAcrossSheets,
        &mut folded,
    ) {
        Ok(()) => folded.finish(),
        Err(kind) => Value::Error(kind),
    }
}

fn aggregate_collected(
    engine: &Engine<'_>,
    values: Vec<ArgumentValue>,
    aggregate: Aggregate,
) -> Value {
    let mut folded = NumberFold::new(engine, aggregate);
    for value in values {
        folded.value(
            value.value,
            value.from_collection,
            value.from_single_cell_reference,
        );
    }
    folded.finish()
}

/// SUM, AVERAGE, MIN, MAX, or PRODUCT of the argument values in order, up to the first that makes
/// it an error.
struct NumberFold<'engine, 'workbook> {
    engine: &'engine Engine<'workbook>,
    aggregate: Aggregate,
    sum: ExcelSum,
    result: f64,
    count: u64,
    error: Option<ErrorKind>,
}

impl<'engine, 'workbook> NumberFold<'engine, 'workbook> {
    fn new(engine: &'engine Engine<'workbook>, aggregate: Aggregate) -> Self {
        Self {
            engine,
            aggregate,
            sum: ExcelSum::correcting_final_cancellation(engine),
            result: 0.0,
            count: 0,
            error: None,
        }
    }

    fn add(&mut self, value: ValueRef<'_>, from_collection: bool) {
        if self.error.is_some() {
            return;
        }
        let number = match value {
            ValueRef::Number(number) => number,
            ValueRef::Logical(logical) if !from_collection => {
                if logical {
                    1.0
                } else {
                    0.0
                }
            }
            ValueRef::Text(text) if !from_collection => {
                match self.engine.numeric_text().number(text) {
                    Some(number) => number,
                    None => {
                        self.error = Some(ErrorKind::Value);
                        return;
                    }
                }
            }
            ValueRef::Error(kind) => {
                self.error = Some(kind);
                return;
            }
            ValueRef::Blank | ValueRef::Text(_) | ValueRef::Logical(_) => return,
        };
        match self.aggregate {
            Aggregate::Sum | Aggregate::Average => self.sum.add(number),
            Aggregate::Min => {
                self.result = if self.count == 0 {
                    number
                } else {
                    self.result.min(number)
                }
            }
            Aggregate::Max => {
                self.result = if self.count == 0 {
                    number
                } else {
                    self.result.max(number)
                }
            }
            Aggregate::Product => {
                self.result = if self.count == 0 { 1.0 } else { self.result } * number;
            }
        }
        self.count += 1;
    }

    fn finish(self) -> Value {
        if let Some(kind) = self.error {
            return Value::Error(kind);
        }
        let result = match self.aggregate {
            Aggregate::Sum => self.sum.total(),
            Aggregate::Average if self.count == 0 => return Value::Error(ErrorKind::Div0),
            Aggregate::Average => self.sum.total() / self.count as f64,
            Aggregate::Min | Aggregate::Max | Aggregate::Product => self.result,
        };
        finite_number(result)
    }
}

impl ArgumentSink for NumberFold<'_, '_> {
    fn value(&mut self, value: Value, from_collection: bool, _: bool) {
        self.add(ValueRef::from(&value), from_collection);
    }

    fn cell(&mut self, value: ValueRef<'_>, _: bool) {
        self.add(value, true);
    }
}

fn count_numbers(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    let mut counted = NumberCount::new(engine.numeric_text());
    match visit_argument_values_with_policy(
        engine,
        context,
        args,
        SheetSpanPolicy::CollectAcrossSheets,
        &mut counted,
    ) {
        Ok(()) => counted.finish(),
        Err(kind) => Value::Error(kind),
    }
}

fn count_collected(values: Vec<ArgumentValue>, numeric_text: NumericText) -> Value {
    let mut counted = NumberCount::new(numeric_text);
    for value in values {
        counted.value(
            value.value,
            value.from_collection,
            value.from_single_cell_reference,
        );
    }
    counted.finish()
}

/// COUNT of the argument values in order, up to the first engine issue.
struct NumberCount {
    numeric_text: NumericText,
    count: u64,
    issue: Option<ErrorKind>,
}

impl NumberCount {
    const fn new(numeric_text: NumericText) -> Self {
        Self {
            numeric_text,
            count: 0,
            issue: None,
        }
    }

    fn add(&mut self, value: ValueRef<'_>, from_collection: bool) {
        if self.issue.is_some() {
            return;
        }
        match value {
            ValueRef::Number(_) => self.count += 1,
            ValueRef::Logical(_) if !from_collection => self.count += 1,
            ValueRef::Text(text)
                if !from_collection && self.numeric_text.number(text).is_some() =>
            {
                self.count += 1;
            }
            ValueRef::Error(kind) if kind.is_engine_issue() => self.issue = Some(kind),
            ValueRef::Error(_) | ValueRef::Blank | ValueRef::Text(_) | ValueRef::Logical(_) => {}
        }
    }

    fn finish(self) -> Value {
        match self.issue {
            Some(kind) => Value::Error(kind),
            None => Value::Number(self.count as f64),
        }
    }
}

impl ArgumentSink for NumberCount {
    fn value(&mut self, value: Value, from_collection: bool, _: bool) {
        self.add(ValueRef::from(&value), from_collection);
    }

    fn cell(&mut self, value: ValueRef<'_>, _: bool) {
        self.add(value, true);
    }
}

fn count_nonblank(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    match collect_argument_values_with_policy(
        engine,
        context,
        args,
        SheetSpanPolicy::CollectAcrossSheets,
    ) {
        Ok(values) => count_nonblank_collected(&values),
        Err(kind) => Value::Error(kind),
    }
}

fn count_nonblank_collected(values: &[ArgumentValue]) -> Value {
    let mut count = 0_u64;
    for item in values {
        match item.value {
            Value::Error(kind) if kind.is_engine_issue() => return Value::Error(kind),
            Value::Blank => {}
            Value::Number(_) | Value::Text(_) | Value::Logical(_) | Value::Error(_) => count += 1,
        }
    }
    Value::Number(count as f64)
}

fn count_blank(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() != 1 {
        return Value::Error(ErrorKind::Value);
    }
    let rect = match engine.resolve_worksheet_rect_expr(context, &args[0]) {
        Ok(rect) => rect,
        Err(kind) => return Value::Error(kind),
    };
    let cells = rect.height() * rect.width();
    if let Err(kind) = engine.ensure_array_cells(cells) {
        return Value::Error(kind);
    }
    let mut count = 0_u64;
    let mut stored = engine.rect_cells(&rect, rect.row_end);
    for row in rect.row_start..=rect.row_end {
        for column in rect.col_start..=rect.col_end {
            let value = match engine.read_stored_reference_cell(
                context,
                (rect.sheet, row, column),
                stored.at(row, column),
            ) {
                Ok(value) => value,
                Err(kind) => return Value::Error(kind),
            };
            if value.is_blank_like() {
                count += 1;
            }
        }
    }
    Value::Number(count as f64)
}

fn subtotal(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 2 {
        return Value::Error(ErrorKind::Value);
    }
    let function = match required_number(engine, context, &args[0]) {
        Ok(number) => number.trunc(),
        Err(kind) => return Value::Error(kind),
    };
    // 101 to 111 name the same aggregates and also skip rows hidden by hand. Rows a filter hides
    // are skipped by both, as Microsoft documents.
    let (operation, skip_hidden_rows) = if (1.0..=11.0).contains(&function) {
        (function, false)
    } else if (101.0..=111.0).contains(&function) {
        (function - 100.0, true)
    } else {
        return Value::Error(ErrorKind::Value);
    };
    // Excel ignores cells that hold another SUBTOTAL or AGGREGATE so nested totals are not
    // counted twice.
    let values = match collect_argument_values_including(
        engine,
        context,
        &args[1..],
        SheetSpanPolicy::CollectAcrossSheets,
        &|cell| {
            !engine.parsed_expr(cell).is_some_and(contains_subtotal_call)
                && !(if skip_hidden_rows {
                    engine.is_row_hidden(cell)
                } else {
                    engine.is_row_filtered(cell)
                })
        },
    ) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    subtotal_operation(engine, context, operation as u8, values)
}

/// Applies `SUBTOTAL` operation 1 through 11, which `AGGREGATE` shares, to collected values.
pub(super) fn subtotal_operation(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    operation: u8,
    values: Vec<ArgumentValue>,
) -> Value {
    let variance = |values, kind, square_root| match excel_numbers(values, engine.numeric_text()) {
        Ok(numbers) => variance_value(engine, context, numbers, kind, square_root),
        Err(kind) => Value::Error(kind),
    };
    match operation {
        1 => aggregate_collected(engine, values, Aggregate::Average),
        2 => count_collected(values, engine.numeric_text()),
        3 => count_nonblank_collected(&values),
        4 => aggregate_collected(engine, values, Aggregate::Max),
        5 => aggregate_collected(engine, values, Aggregate::Min),
        6 => aggregate_collected(engine, values, Aggregate::Product),
        7 => variance(values, VarianceKind::Sample, true),
        8 => variance(values, VarianceKind::Population, true),
        9 => aggregate_collected(engine, values, Aggregate::Sum),
        10 => variance(values, VarianceKind::Sample, false),
        11 => variance(values, VarianceKind::Population, false),
        _ => unreachable!("callers validate the operation"),
    }
}

pub(super) fn contains_subtotal_call(root: &Expr) -> bool {
    let mut pending = vec![root];
    while let Some(expr) = pending.pop() {
        match expr {
            Expr::Call { name, args } => {
                if matches!(normalize_name(name).as_str(), "SUBTOTAL" | "AGGREGATE") {
                    return true;
                }
                pending.extend(args);
            }
            Expr::Invoke { callee, args } => {
                pending.push(callee);
                pending.extend(args);
            }
            Expr::ReferenceUnion { left, right }
            | Expr::ReferenceIntersection { left, right }
            | Expr::Binary { left, right, .. } => pending.extend([&**left, &**right]),
            Expr::Range { start, end } => pending.extend([&**start, &**end]),
            Expr::SpillRef(inner)
            | Expr::ImplicitIntersection(inner)
            | Expr::Unary { operand: inner, .. }
            | Expr::Paren(inner) => pending.push(inner),
            Expr::Array(rows) => pending.extend(rows.iter().flatten()),
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Logical(_)
            | Expr::ErrorLit(_)
            | Expr::Ref(_)
            | Expr::StructuredRef(_)
            | Expr::ExternalReference(_)
            | Expr::QualifiedName { .. }
            | Expr::Name(_)
            | Expr::BuiltinCallable(_)
            | Expr::Missing => {}
        }
    }
    false
}

#[derive(Debug, Clone, Copy)]
enum ConditionalAggregate {
    SumIf,
    SumIfs,
    AverageIf,
    AverageIfs,
}

fn conditional_aggregate(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    operation: ConditionalAggregate,
) -> Value {
    let mut runtime = CriteriaRuntime::new(engine, context);
    let parsed = match parse_conditional_arguments(engine, context, args, operation, &mut runtime) {
        Ok(parsed) => parsed,
        Err(kind) => return Value::Error(kind),
    };
    let iter_rows = engine.operation_row_count(
        parsed
            .criteria
            .iter()
            .map(|(range, _)| range)
            .chain(std::iter::once(&parsed.value_range)),
    );
    let bound = ConditionalScanBound::new(
        engine,
        iter_rows,
        parsed.value_range.width(),
        parsed.criteria.len() + 1,
    );
    bound.value(scan_conditional_aggregate(
        engine,
        context,
        &parsed,
        iter_rows,
        operation,
        &mut runtime,
    ))
}

fn scan_conditional_aggregate(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    parsed: &ConditionalArguments,
    iter_rows: u64,
    operation: ConditionalAggregate,
    runtime: &mut CriteriaRuntime<'_, '_, '_>,
) -> Value {
    if let Some(matches) = indexed_matches(
        engine,
        context,
        parsed
            .criteria
            .iter()
            .map(|(range, criterion)| (range, criterion)),
        iter_rows,
        parsed.value_range.width(),
    ) && let Some(value) =
        indexed_conditional_aggregate(engine, context, parsed, iter_rows, operation, &matches)
    {
        return value;
    }
    let mut total = ExcelSum::plain();
    let mut count = 0_u64;
    let row_end = |range: &Rect| (range.row_start + iter_rows as u32).saturating_sub(1);
    let mut criteria_cells = parsed
        .criteria
        .iter()
        .map(|(range, _)| engine.rect_cells(range, row_end(range)))
        .collect::<Vec<_>>();
    let mut value_cells = engine.rect_cells(&parsed.value_range, row_end(&parsed.value_range));
    for row_offset in 0..iter_rows as u32 {
        for col_offset in 0..parsed.value_range.width() as u32 {
            let mut matched = true;
            for ((range, criterion), stored) in parsed.criteria.iter().zip(&mut criteria_cells) {
                let (row, column) = (range.row_start + row_offset, range.col_start + col_offset);
                let value = match engine.read_stored_reference_cell(
                    context,
                    (range.sheet, row, column),
                    stored.at(row, column),
                ) {
                    Ok(value) => value,
                    Err(kind) => return Value::Error(kind),
                };
                match runtime.matches(criterion, &value) {
                    Ok(true) => {}
                    Ok(false) => {
                        matched = false;
                        break;
                    }
                    Err(kind) => return Value::Error(kind),
                }
            }
            if !matched {
                continue;
            }
            let (row, column) = (
                parsed.value_range.row_start + row_offset,
                parsed.value_range.col_start + col_offset,
            );
            match engine.read_stored_reference_cell(
                context,
                (parsed.value_range.sheet, row, column),
                value_cells.at(row, column),
            ) {
                Err(kind) => return Value::Error(kind),
                Ok(Value::Number(number)) => {
                    total.add(number);
                    count += 1;
                }
                Ok(Value::Error(kind)) => return Value::Error(kind),
                Ok(Value::Blank | Value::Text(_) | Value::Logical(_)) => {}
            }
        }
    }
    conditional_result(operation, total.total(), count)
}

/// Aggregates the value cells of indexed matches as the scan does, or returns `None` when only the
/// scan reports the outcome: a matched value cell holding an error ends the scan at its row, and
/// the scan's charges could reach a limit.
fn indexed_conditional_aggregate(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    parsed: &ConditionalArguments,
    iter_rows: u64,
    operation: ConditionalAggregate,
    matches: &IndexedMatches,
) -> Option<Value> {
    let sum = group_sum(engine, &parsed.value_range, iter_rows, &matches.offsets);
    if sum.has_error {
        return None;
    }
    if let Err(kind) = matches.charge(engine, context, matches.offsets.len() as u64)? {
        return Some(Value::Error(kind));
    }
    Some(conditional_result(operation, sum.total, sum.count))
}

fn conditional_result(operation: ConditionalAggregate, total: f64, count: u64) -> Value {
    match operation {
        ConditionalAggregate::SumIf | ConditionalAggregate::SumIfs => finite_number(total),
        ConditionalAggregate::AverageIf | ConditionalAggregate::AverageIfs if count == 0 => {
            Value::Error(ErrorKind::Div0)
        }
        ConditionalAggregate::AverageIf | ConditionalAggregate::AverageIfs => {
            finite_number(total / count as f64)
        }
    }
}

struct ConditionalArguments {
    value_range: Rect,
    criteria: Vec<(Rect, CompiledCriteria)>,
}

fn parse_conditional_arguments(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    operation: ConditionalAggregate,
    runtime: &mut CriteriaRuntime<'_, '_, '_>,
) -> Result<ConditionalArguments, ErrorKind> {
    if matches!(
        operation,
        ConditionalAggregate::SumIf | ConditionalAggregate::AverageIf
    ) {
        if args.len() < 2 || args.len() > 3 {
            return Err(ErrorKind::Value);
        }
        let criteria_range = engine.resolve_worksheet_rect_expr(context, &args[0])?;
        // An omitted sum range is the criteria range already resolved, not a second resolution
        // of its expression.
        let value_anchor = match args.get(2) {
            Some(sum_range) => engine.resolve_worksheet_rect_expr(context, sum_range)?,
            None => criteria_range,
        };
        let value_range = value_anchor
            .resized_from_anchor(criteria_range.height(), criteria_range.width())
            .ok_or(ErrorKind::Ref)?;
        let criterion = runtime.compile_criteria(&engine.eval_scalar(context, &args[1]))?;
        return Ok(ConditionalArguments {
            value_range,
            criteria: vec![(criteria_range, criterion)],
        });
    }

    let (value_expr, pairs): (&Expr, &[Expr]) = match operation {
        ConditionalAggregate::SumIfs | ConditionalAggregate::AverageIfs => {
            if args.len() < 3 || args.len().is_multiple_of(2) {
                return Err(ErrorKind::Value);
            }
            (&args[0], &args[1..])
        }
        ConditionalAggregate::SumIf | ConditionalAggregate::AverageIf => {
            unreachable!("single-criteria operations return above")
        }
    };
    let value_range = engine.resolve_worksheet_rect_expr(context, value_expr)?;
    let mut criteria = Vec::new();
    for pair in pairs.chunks_exact(2) {
        let range = engine.resolve_worksheet_rect_expr(context, &pair[0])?;
        if range.height() != value_range.height() || range.width() != value_range.width() {
            return Err(ErrorKind::Value);
        }
        let criterion = runtime.compile_criteria(&engine.eval_scalar(context, &pair[1]))?;
        criteria.push((range, criterion));
    }
    Ok(ConditionalArguments {
        value_range,
        criteria,
    })
}

fn finite_number(number: f64) -> Value {
    if number.is_finite() {
        Value::Number(number)
    } else {
        Value::Error(ErrorKind::Num)
    }
}
