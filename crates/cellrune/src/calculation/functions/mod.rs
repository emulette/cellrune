use std::borrow::Cow;
use std::collections::BTreeSet;

use super::ast::Expr;
use super::eval::{Engine, EvalContext};
use super::lambda::{LocalNamePolicy, definition_from_args, validate_local_name};
use super::scope::{ArrayEvaluation, canonical_local_name};
use super::sheet_span::SheetSpanPolicy;
use super::value::{ErrorKind, Value};
pub(in crate::calculation) use descriptor::{BuiltinCallable, FunctionResultKind};
use descriptor::{CompatibilityVersion, DependencyKind, FunctionDescriptor};
pub(in crate::calculation) use future_function::future_function_prefix;
use kernel::ArrayEvaluator;
pub(in crate::calculation) use kernel::{DynamicFunction, Evaluator};

mod aggregate;
mod aggregate_function;
mod amortization;
mod array;
mod array_common;
mod array_reshape;
mod array_sort;
mod baht_text;
mod calendar;
mod cell_format_info;
mod combinatorics;
mod complex;
mod contract;
mod convert;
mod criteria_index;
mod criteria_runtime;
mod database;
mod database_criteria;
mod date;
mod date_additional;
pub(super) mod descriptor;
mod distribution;
mod dynamic;
mod elementwise;
mod engineering;
mod engineering_complex;
mod filter_xml;
mod financial;
mod financial_additional;
mod fixed_income;
mod future_function;
mod grouped;
mod grouping_kernel;
mod grouping_options;
mod grouping_output;
mod information;
pub(in crate::calculation) mod kernel;
mod legacy;
mod letter_case;
mod linear_algebra;
mod logical;
mod lookup;
mod lookup_common;
mod lookup_index;
mod lookup_search;
mod math;
mod modern_array;
mod modern_text;
mod moments;
mod number_value;
mod prepared_calls;
mod random;
mod reference_introspection;
mod regex_common;
mod regex_options;
mod regex_pattern;
mod regex_text;
mod regression;
mod roman_numeral;
mod special_functions;
mod statistical;
mod statistical_additional;
mod statistical_array;
mod sum_of_squares;
mod text;
mod text_additional;
mod text_common;
mod text_double_byte;
mod text_split;
mod trigonometry;
mod url_encoding;
mod util;
mod xmatch;

pub(crate) use calendar::{calendar_date_exists, serial_from_calendar_date};
pub(in crate::calculation) use calendar::{date_from_serial, weekday_monday_zero};
pub(super) use dynamic::{
    helper_array_with_trace, helper_scalar_with_trace, invoke_callable, lambda_scope_value,
    let_reference, let_scope_value, map_scalar_with_trace, reduce_scope_value, with_let_scope,
};
pub(super) use lookup_index::LookupIndexCache;
pub(super) use regex_common::RegexCache;

struct CallArguments<'formula> {
    expressions: Cow<'formula, [Expr]>,
}

impl<'formula> CallArguments<'formula> {
    /// The prepared arguments of a call the engine evaluates: the list the expression being
    /// evaluated keeps for it, or a list prepared now when it keeps none.
    fn for_call(
        context: EvalContext<'formula>,
        descriptor: FunctionDescriptor,
        expressions: &'formula [Expr],
    ) -> Self {
        if !expressions.is_empty()
            && Self::takes_defaults(descriptor, expressions)
            && let Some(prepared) = context
                .argument_owner()
                .and_then(|owner| owner.prepared(expressions))
        {
            return Self {
                expressions: Cow::Borrowed(prepared),
            };
        }
        Self::prepare(descriptor, expressions)
    }

    /// Whether [`Self::prepare`] puts a default in place of an argument of `expressions`.
    fn takes_defaults(descriptor: FunctionDescriptor, expressions: &[Expr]) -> bool {
        let contract = descriptor.call_contract();
        let takes = |position, trigger| {
            contract
                .default_at(position, trigger)
                .and_then(materialize_default)
                .is_some()
        };
        expressions
            .iter()
            .enumerate()
            .any(|(position, expression)| {
                matches!(expression, Expr::Missing)
                    && takes(position, contract::DefaultTrigger::Missing)
            })
            || contract.maximum_arity().is_some_and(|maximum| {
                expressions.len() < usize::from(maximum)
                    && takes(expressions.len(), contract::DefaultTrigger::Absent)
            })
    }

    fn prepare(descriptor: FunctionDescriptor, expressions: &'formula [Expr]) -> Self {
        let contract = descriptor.call_contract();
        let mut prepared = Cow::Borrowed(expressions);
        for position in 0..prepared.len() {
            if !matches!(prepared.as_ref()[position], Expr::Missing) {
                continue;
            }
            let Some(value) = contract.default_at(position, contract::DefaultTrigger::Missing)
            else {
                continue;
            };
            if let Some(expression) = materialize_default(value) {
                prepared.to_mut()[position] = expression;
            }
        }
        if let Some(maximum) = contract.maximum_arity() {
            for position in prepared.len()..usize::from(maximum) {
                let Some(value) = contract.default_at(position, contract::DefaultTrigger::Absent)
                else {
                    break;
                };
                let Some(expression) = materialize_default(value) else {
                    break;
                };
                prepared.to_mut().push(expression);
            }
        }
        Self {
            expressions: prepared,
        }
    }

    fn as_slice(&self) -> &[Expr] {
        &self.expressions
    }
}

fn materialize_default(value: contract::ArgumentDefaultValue) -> Option<Expr> {
    match value {
        contract::ArgumentDefaultValue::Omitted => None,
        contract::ArgumentDefaultValue::Number(number) => Some(Expr::number(number)),
        contract::ArgumentDefaultValue::Text(text) => Some(Expr::Text(text.to_owned())),
        contract::ArgumentDefaultValue::Logical(logical) => Some(Expr::Logical(logical)),
        contract::ArgumentDefaultValue::NotAvailable => Some(Expr::ErrorLit(ErrorKind::NA)),
        contract::ArgumentDefaultValue::CalculationError => Some(Expr::ErrorLit(ErrorKind::Calc)),
        // These defaults describe evaluator context rather than a value expression. Preserving the
        // original omission lets the typed kernel distinguish an omitted argument from an explicit
        // expression with the same source value.
        contract::ArgumentDefaultValue::CallerReference
        | contract::ArgumentDefaultValue::CriteriaRange
        | contract::ArgumentDefaultValue::EmptyCollection
        | contract::ArgumentDefaultValue::IndexColumn
        | contract::ArgumentDefaultValue::LinkLocation
        | contract::ArgumentDefaultValue::LookupVector
        | contract::ArgumentDefaultValue::NoPadding
        | contract::ArgumentDefaultValue::NoSheetQualifier
        | contract::ArgumentDefaultValue::NoUpperBound
        | contract::ArgumentDefaultValue::AllOccurrences
        | contract::ArgumentDefaultValue::SourceRows
        | contract::ArgumentDefaultValue::SourceColumns => None,
    }
}

pub(in crate::calculation) fn call_function_evaluation(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    name: &str,
    args: &[Expr],
) -> super::scope::ScalarEvaluation {
    if let Some(value) = callable_call_scope(engine, context, name, args) {
        return engine.scalar_from_scope(context, &value);
    }
    let Some(descriptor) = descriptor::resolve(name) else {
        return super::scope::ScalarEvaluation::new(Value::Error(ErrorKind::Unsupported));
    };
    if !call_shape_is_valid(descriptor, args) {
        return super::scope::ScalarEvaluation::new(Value::Error(ErrorKind::Value));
    }
    let written = args;
    let prepared = CallArguments::for_call(context, descriptor, args);
    let args = prepared.as_slice();
    let context = context.with_arguments(args);
    if let Some(kind) = direct_sheet_span_error(engine, context, descriptor, args)
        .or_else(|| elementwise::range_argument_error(engine, context, descriptor, args))
    {
        return super::scope::ScalarEvaluation::new(Value::Error(kind));
    }
    evaluate_prepared(descriptor, engine, context, args, written)
}

/// Evaluates a call to `descriptor` with its prepared arguments; `written` holds the arguments as
/// the formula wrote them.
fn evaluate_prepared(
    descriptor: FunctionDescriptor,
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    written: &[Expr],
) -> super::scope::ScalarEvaluation {
    let context = context.reading_toolpak_arguments(descriptor.is_analysis_toolpak());
    match descriptor.evaluator() {
        Evaluator::Dynamic(kernel::DynamicFunction::Map) => {
            map_scalar_with_trace(engine, context, args)
        }
        Evaluator::Dynamic(kernel::DynamicFunction::ByRow) => {
            helper_scalar_with_trace(engine, context, kernel::DynamicArrayFunction::ByRow, args)
        }
        Evaluator::Dynamic(kernel::DynamicFunction::ByCol) => {
            helper_scalar_with_trace(engine, context, kernel::DynamicArrayFunction::ByCol, args)
        }
        Evaluator::Dynamic(kernel::DynamicFunction::MakeArray) => helper_scalar_with_trace(
            engine,
            context,
            kernel::DynamicArrayFunction::MakeArray,
            args,
        ),
        Evaluator::Dynamic(kernel::DynamicFunction::Reduce) => {
            helper_scalar_with_trace(engine, context, kernel::DynamicArrayFunction::Reduce, args)
        }
        Evaluator::Dynamic(kernel::DynamicFunction::Scan) => {
            helper_scalar_with_trace(engine, context, kernel::DynamicArrayFunction::Scan, args)
        }
        Evaluator::Dynamic(kernel::DynamicFunction::Let) => {
            let value = let_scope_value(engine, context, args);
            engine.scalar_from_scope(context, &value)
        }
        Evaluator::Dynamic(kernel::DynamicFunction::Lambda) => {
            let value = lambda_scope_value(context, args, None);
            engine.scalar_from_scope(context, &value)
        }
        _ => super::scope::ScalarEvaluation::new(dispatch_scalar(
            descriptor, engine, context, args, written,
        )),
    }
}

/// Calls a scalar kernel with the prepared arguments; `written` holds the arguments as the formula
/// wrote them, before omitted ones took their defaults.
fn dispatch_scalar(
    descriptor: FunctionDescriptor,
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    written: &[Expr],
) -> Value {
    match descriptor.evaluator() {
        Evaluator::Legacy(function) => legacy::call_legacy(engine, context, function, args),
        Evaluator::Logical(function) => logical::call(engine, context, function, args),
        Evaluator::Aggregate(function) => aggregate::call(engine, context, function, args),
        Evaluator::Grouped(function) => grouped::call_scalar(engine, context, function, args),
        Evaluator::Database(function) => database::call(engine, context, function, args),
        Evaluator::Math(function) => math::call(engine, context, function, args),
        Evaluator::Roman(function) => roman_numeral::call(engine, context, function, args),
        Evaluator::Trigonometry(function) => trigonometry::call(engine, context, function, args),
        Evaluator::Combinatorics(function) => combinatorics::call(engine, context, function, args),
        Evaluator::SumOfSquares(function) => sum_of_squares::call(engine, context, function, args),
        Evaluator::Engineering(function) => engineering::call(engine, context, function, args),
        Evaluator::Lookup(function) => lookup::call(engine, context, function, args),
        Evaluator::Information(function) => information::call(engine, context, function, args),
        Evaluator::Text(function) => text::call(engine, context, function, args),
        Evaluator::TextAdditional(function) => {
            text_additional::call(engine, context, function, args, written)
        }
        Evaluator::ModernText(function) => {
            modern_text::call_scalar(engine, context, function, args)
        }
        Evaluator::Date(function) => date::call(engine, context, function, args),
        Evaluator::DateAdditional(function) => {
            date_additional::call(engine, context, function, args)
        }
        Evaluator::Dynamic(function) => dynamic::call(engine, context, function, args),
        Evaluator::Array(function) => array::call_scalar(engine, context, function, args),
        Evaluator::Regression(function) => regression::call_scalar(engine, context, function, args),
        Evaluator::Statistical(function) => statistical::call(engine, context, function, args),
        Evaluator::StatisticalAdditional(function) => {
            statistical_additional::call(engine, context, function, args)
        }
        Evaluator::Distribution(function) => distribution::call(engine, context, function, args),
        Evaluator::Financial(function) => financial::call(engine, context, function, args),
        Evaluator::FinancialAdditional(function) => {
            financial_additional::call(engine, context, function, args)
        }
        Evaluator::FixedIncome(function) => fixed_income::call(engine, context, function, args),
        Evaluator::Areas => areas(engine, context, args),
    }
}

fn areas(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    let [reference] = args else {
        return Value::Error(ErrorKind::Value);
    };
    match engine.resolve_reference_value_expr(context, reference) {
        Ok(super::runtime::ReferenceValue::Empty) => Value::Error(ErrorKind::Ref),
        Ok(reference) if reference.has_sheet_span() => Value::Error(ErrorKind::Value),
        Ok(reference) => Value::Number(reference.area_count() as f64),
        Err(kind) => Value::Error(kind),
    }
}

pub(super) fn callable_call_scope(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    name: &str,
    args: &[Expr],
) -> Option<super::scope::ScopeValue> {
    let value = engine.eval_callable_name_shadow_scope_value(context, name)?;
    Some(invoke_scope_value(engine, context, value, args))
}

pub(in crate::calculation) fn intrinsic_scope_value(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    name: &str,
    args: &[Expr],
) -> Option<super::scope::ScopeValue> {
    let descriptor = descriptor::resolve(name)?;
    if !call_shape_is_valid(descriptor, args) {
        return Some(super::scope::ScopeValue::Scalar(
            super::scope::ScalarEvaluation::new(Value::Error(ErrorKind::Value)),
        ));
    }
    match descriptor.evaluator() {
        Evaluator::Dynamic(kernel::DynamicFunction::Let) => {
            Some(let_scope_value(engine, context, args))
        }
        Evaluator::Dynamic(kernel::DynamicFunction::Lambda) => {
            Some(lambda_scope_value(context, args, None))
        }
        _ => None,
    }
}

pub(in crate::calculation) fn invoke_scope_value(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    value: super::scope::ScopeValue,
    args: &[Expr],
) -> super::scope::ScopeValue {
    if let Some(kind) = value.engine_issue() {
        return super::scope::ScopeValue::Scalar(super::scope::ScalarEvaluation::new(
            Value::Error(kind),
        ));
    }
    match value {
        super::scope::ScopeValue::Callable(callable) => {
            invoke_callable(engine, context, &callable, args)
        }
        super::scope::ScopeValue::Scalar(evaluated)
            if matches!(evaluated.value, Value::Error(_)) =>
        {
            super::scope::ScopeValue::Scalar(evaluated)
        }
        _ => super::scope::ScopeValue::Scalar(super::scope::ScalarEvaluation::new(Value::Error(
            ErrorKind::Value,
        ))),
    }
}

fn direct_sheet_span_error(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    descriptor: FunctionDescriptor,
    args: &[Expr],
) -> Option<ErrorKind> {
    if matches!(
        descriptor.dependency_kind(),
        DependencyKind::ReferenceMetadataOnly(
            descriptor::ReferenceMetadataKind::Predicate
                | descriptor::ReferenceMetadataKind::FormulaPredicate
        )
    ) {
        return None;
    }
    let policy = descriptor.sheet_span_policy();
    if matches!(policy, SheetSpanPolicy::CollectAcrossSheets) {
        return None;
    }
    let layout = descriptor.call_contract().layout();
    let has_multi_sheet_argument = args
        .iter()
        .enumerate()
        .filter(|(index, arg)| {
            !is_let_expression(arg)
                && !matches!(
                    layout.mode_at(*index, args.len()),
                    Some(
                        contract::ArgumentMode::Callable
                            | contract::ArgumentMode::Deferred
                            | contract::ArgumentMode::BindingName
                    )
                )
        })
        .any(|(_, arg)| spans_sheets(engine, context, arg));
    if !has_multi_sheet_argument {
        return None;
    }
    Some(match policy {
        SheetSpanPolicy::ReturnExcelError(kind) => kind,
        SheetSpanPolicy::Unsupported => ErrorKind::Unsupported,
        SheetSpanPolicy::CollectAcrossSheets => {
            unreachable!("collecting policies returned before argument inspection")
        }
    })
}

/// Whether `expr` resolves to a reference across sheets.
fn spans_sheets(engine: &Engine<'_>, context: EvalContext<'_>, expr: &Expr) -> bool {
    may_span_sheets(expr)
        && engine
            .resolve_reference_value_expr(context.without_reference_work_charge(), expr)
            .is_ok_and(|reference| reference.has_sheet_span())
}

/// Whether `expr` may resolve to a reference across sheets: it writes a sheet range such as
/// `Sheet1:Sheet3!A1`, or reads a name or a call that may hold one. Resolving any other argument
/// only to look for a sheet span would evaluate its conditions and indexes a second time.
fn may_span_sheets(expr: &Expr) -> bool {
    crate::calculation::stack::grow(|| match expr {
        Expr::Ref(reference) => reference
            .sheet
            .as_ref()
            .is_some_and(|prefix| prefix.end_name.is_some()),
        Expr::Name(_) | Expr::QualifiedName { .. } | Expr::Invoke { .. } => true,
        Expr::Call { name, args } => {
            !is_supported_function(name) || args.iter().any(may_span_sheets)
        }
        Expr::Range {
            start: left,
            end: right,
        }
        | Expr::ReferenceUnion { left, right }
        | Expr::ReferenceIntersection { left, right } => {
            may_span_sheets(left) || may_span_sheets(right)
        }
        Expr::Paren(inner) | Expr::SpillRef(inner) | Expr::ImplicitIntersection(inner) => {
            may_span_sheets(inner)
        }
        _ => false,
    })
}

fn is_let_expression(expr: &Expr) -> bool {
    crate::calculation::stack::grow(|| match expr {
        Expr::Paren(inner) => is_let_expression(inner),
        Expr::Call { name, .. } => {
            function_evaluator(name) == Some(Evaluator::Dynamic(DynamicFunction::Let))
        }
        _ => false,
    })
}

pub(super) fn call_function_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    name: &str,
    args: &[Expr],
) -> Option<Result<ArrayEvaluation, ErrorKind>> {
    let descriptor = descriptor::resolve(name)?;
    if !call_shape_is_valid(descriptor, args) {
        return descriptor.array_evaluator().map(|_| Err(ErrorKind::Value));
    }
    let written = args;
    let prepared = CallArguments::for_call(context, descriptor, args);
    let args = prepared.as_slice();
    let context = context.with_arguments(args);
    let Some(evaluator) = descriptor.array_evaluator() else {
        return elementwise::call(engine, context, descriptor, args, written);
    };
    if !evaluator.reads_value_arrays()
        && elementwise::value_argument_holds_array_value(engine, context, descriptor, args)
    {
        return Some(Err(ErrorKind::Unsupported));
    }
    match evaluator {
        ArrayEvaluator::Legacy(function) => {
            legacy::call_legacy_array(engine, context, function, args)
                .map(|result| result.map(ArrayEvaluation::new))
        }
        ArrayEvaluator::Type => {
            Some(information::type_array(engine, context, args).map(ArrayEvaluation::new))
        }
        ArrayEvaluator::Dynamic(function) => {
            Some(helper_array_with_trace(engine, context, function, args))
        }
        ArrayEvaluator::Map => Some(dynamic::map_array_with_trace(engine, context, args)),
        ArrayEvaluator::Array(function) => {
            Some(array::call_array(engine, context, function, args).map(ArrayEvaluation::new))
        }
        ArrayEvaluator::Regression(function) => {
            Some(regression::call_array(engine, context, function, args).map(ArrayEvaluation::new))
        }
        ArrayEvaluator::ModernText(function) => {
            Some(modern_text::call_array(engine, context, function, args).map(ArrayEvaluation::new))
        }
        ArrayEvaluator::Grouped(function) => {
            Some(grouped::call_array(engine, context, function, args))
        }
        ArrayEvaluator::Selection(kernel::SelectionFunction::Choose) => {
            Some(lookup::choose_array(engine, context, args).map(ArrayEvaluation::new))
        }
        ArrayEvaluator::Selection(kernel::SelectionFunction::Ifs) => {
            Some(logical::ifs_array(engine, context, args).map(ArrayEvaluation::new))
        }
        ArrayEvaluator::Selection(kernel::SelectionFunction::Switch) => {
            Some(logical::switch_array(engine, context, args).map(ArrayEvaluation::new))
        }
        ArrayEvaluator::OrderStatistic(function) => {
            statistical::order_statistic_array(engine, context, function, args)
                .map(|result| result.map(ArrayEvaluation::new))
        }
        ArrayEvaluator::XLookup => {
            Some(lookup::call_xlookup_array(engine, context, args).map(ArrayEvaluation::new))
        }
    }
}

fn call_shape_is_valid(descriptor: FunctionDescriptor, args: &[Expr]) -> bool {
    let contract = descriptor.call_contract();
    if !contract.arity().accepts(args.len()) {
        return false;
    }
    args.iter().enumerate().all(|(index, argument)| {
        let Some(mode) = contract.layout().mode_at(index, args.len()) else {
            return false;
        };
        if matches!(mode, contract::ArgumentMode::BindingName) && !matches!(argument, Expr::Name(_))
        {
            return false;
        }
        if matches!(argument, Expr::Missing) {
            let behavior = contract.missing_behavior_at(index);
            if matches!(
                mode,
                contract::ArgumentMode::Callable | contract::ArgumentMode::BindingName
            ) && matches!(behavior, contract::MissingArgumentBehavior::CoerceToBlank)
            {
                return false;
            }
        }
        true
    })
}

pub(in crate::calculation) fn function_call_shape_is_valid(name: &str, args: &[Expr]) -> bool {
    descriptor::resolve(name).is_some_and(|descriptor| call_shape_is_valid(descriptor, args))
}

pub(in crate::calculation) fn function_arguments_are_reachable(
    name: &str,
    args: &[Expr],
    max_let_bindings: u64,
) -> bool {
    let Some(descriptor) = descriptor::resolve(name) else {
        return false;
    };
    if !call_shape_is_valid(descriptor, args) {
        return false;
    }
    match descriptor.evaluator() {
        Evaluator::Dynamic(DynamicFunction::Let) => {
            let binding_count = (args.len() - 1) / 2;
            if u64::try_from(binding_count).map_or(true, |count| count > max_let_bindings) {
                return false;
            }
            let mut names = BTreeSet::new();
            args[..args.len() - 1].chunks_exact(2).all(|pair| {
                let Expr::Name(name) = &pair[0] else {
                    return false;
                };
                validate_local_name(name, LocalNamePolicy::Let)
                    .is_some_and(|name| names.insert(name.into_string()))
            })
        }
        Evaluator::Dynamic(DynamicFunction::Lambda) => definition_from_args(args).is_some(),
        _ => true,
    }
}

pub(in crate::calculation) fn builtin_callable(name: &str) -> Option<BuiltinCallable> {
    descriptor::resolve(name).and_then(FunctionDescriptor::builtin_callable)
}

pub(in crate::calculation) fn storage_builtin_callable(name: &str) -> Option<BuiltinCallable> {
    let upper = name.to_ascii_uppercase();
    let mut spelling = upper.as_str();
    while let Some(stripped) = spelling
        .strip_prefix("_XLFN.")
        .or_else(|| spelling.strip_prefix("_XLUDF."))
        .or_else(|| spelling.strip_prefix("_XLWS."))
    {
        spelling = stripped;
    }
    let canonical = spelling.strip_prefix("_XLETA.")?;
    builtin_callable(canonical)
}

pub(in crate::calculation) fn function_argument_is_callable(
    name: &str,
    index: usize,
    argument_count: usize,
) -> bool {
    descriptor::resolve(name).is_some_and(|descriptor| {
        descriptor
            .call_contract()
            .layout()
            .mode_at(index, argument_count)
            == Some(contract::ArgumentMode::Callable)
    })
}

pub(in crate::calculation) fn builtin_callable_accepts(
    callable: BuiltinCallable,
    argument_count: usize,
) -> bool {
    descriptor::callable_descriptor(callable)
        .call_contract()
        .arity()
        .accepts(argument_count)
}

pub(in crate::calculation) fn builtin_invocation_arguments_are_reachable(
    callee: &Expr,
    args: &[Expr],
    resolve_shadow: impl FnOnce(&str) -> CallableShadow,
) -> bool {
    let Some(callable) = direct_builtin_callable(callee) else {
        return true;
    };
    let shadow = resolve_shadow(callable.canonical_name());
    callable_shadow_arguments_are_reachable(shadow, Some(callable), args.len())
}

pub(in crate::calculation) fn callable_shadow_arguments_are_reachable(
    shadow: CallableShadow,
    unshadowed_builtin: Option<BuiltinCallable>,
    argument_count: usize,
) -> bool {
    match shadow {
        CallableShadow::Unshadowed => unshadowed_builtin
            .is_none_or(|callable| builtin_callable_accepts(callable, argument_count)),
        CallableShadow::Callable(arity) => arity.accepts(argument_count),
        CallableShadow::Unknown => true,
        CallableShadow::DefinitelyNonCallable | CallableShadow::CyclicNonCallable => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::calculation) enum CallableShadow {
    Unshadowed,
    Callable(CallableArity),
    Unknown,
    DefinitelyNonCallable,
    CyclicNonCallable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::calculation) enum CallableArity {
    Between { fewest: usize, most: usize },
    Builtin(BuiltinCallable),
}

impl CallableArity {
    fn accepts(self, argument_count: usize) -> bool {
        match self {
            Self::Between { fewest, most } => (fewest..=most).contains(&argument_count),
            Self::Builtin(callable) => builtin_callable_accepts(callable, argument_count),
        }
    }
}

pub(in crate::calculation) fn classify_callable_value<E>(
    expr: &Expr,
    locals: &[(String, CallableShadow)],
    max_let_bindings: u64,
    resolve_name: &mut impl FnMut(&str) -> Result<CallableShadow, E>,
) -> Result<CallableShadow, E> {
    crate::calculation::stack::grow(|| match expr {
        Expr::Paren(inner) => {
            classify_callable_value(inner, locals, max_let_bindings, resolve_name)
        }
        Expr::Name(name) => {
            let key = canonical_local_name(name);
            if let Some((_, state)) = locals.iter().rev().find(|(local, _)| local == &key) {
                return Ok(*state);
            }
            resolve_name(name).map(|state| match state {
                CallableShadow::Unshadowed => CallableShadow::DefinitelyNonCallable,
                state => state,
            })
        }
        Expr::BuiltinCallable(callable) => {
            let name = callable.canonical_name();
            let key = canonical_local_name(name);
            if let Some((_, state)) = locals.iter().rev().find(|(local, _)| local == &key) {
                return Ok(*state);
            }
            resolve_name(name).map(|state| match state {
                CallableShadow::Unshadowed => {
                    CallableShadow::Callable(CallableArity::Builtin(*callable))
                }
                state => state,
            })
        }
        Expr::Call { name, args } => {
            let key = canonical_local_name(name);
            let shadow =
                if let Some((_, state)) = locals.iter().rev().find(|(local, _)| local == &key) {
                    *state
                } else {
                    resolve_name(name)?
                };
            match shadow {
                CallableShadow::DefinitelyNonCallable | CallableShadow::CyclicNonCallable => {
                    return Ok(CallableShadow::DefinitelyNonCallable);
                }
                CallableShadow::Callable(_) | CallableShadow::Unknown => {
                    return Ok(CallableShadow::Unknown);
                }
                CallableShadow::Unshadowed => {}
            }
            match function_evaluator(name) {
                Some(Evaluator::Dynamic(DynamicFunction::Lambda)) => Ok(definition_from_args(args)
                    .map_or(CallableShadow::DefinitelyNonCallable, |definition| {
                        CallableShadow::Callable(CallableArity::Between {
                            fewest: definition.required_arguments(),
                            most: definition.parameters().len(),
                        })
                    })),
                Some(Evaluator::Dynamic(DynamicFunction::Let))
                    if function_arguments_are_reachable(name, args, max_let_bindings) =>
                {
                    let (final_expr, pairs) = args
                        .split_last()
                        .expect("reachable LET has a final expression");
                    let mut let_locals = locals.to_vec();
                    for pair in pairs.chunks_exact(2) {
                        let state = classify_callable_value(
                            &pair[1],
                            &let_locals,
                            max_let_bindings,
                            resolve_name,
                        )?;
                        let Expr::Name(binding_name) = &pair[0] else {
                            return Ok(CallableShadow::DefinitelyNonCallable);
                        };
                        let_locals.push((canonical_local_name(binding_name), state));
                    }
                    classify_callable_value(final_expr, &let_locals, max_let_bindings, resolve_name)
                }
                Some(Evaluator::Dynamic(DynamicFunction::Let)) => {
                    Ok(CallableShadow::DefinitelyNonCallable)
                }
                _ if matches!(
                    function_result_kind(name),
                    Some(FunctionResultKind::Callable | FunctionResultKind::Contextual)
                ) =>
                {
                    Ok(CallableShadow::Unknown)
                }
                _ => Ok(CallableShadow::DefinitelyNonCallable),
            }
        }
        Expr::Invoke { callee, .. } => {
            let callee = classify_callable_value(callee, locals, max_let_bindings, resolve_name)?;
            Ok(match callee {
                CallableShadow::DefinitelyNonCallable | CallableShadow::CyclicNonCallable => {
                    CallableShadow::DefinitelyNonCallable
                }
                CallableShadow::Unshadowed
                | CallableShadow::Callable(_)
                | CallableShadow::Unknown => CallableShadow::Unknown,
            })
        }
        Expr::Number(_)
        | Expr::Text(_)
        | Expr::Logical(_)
        | Expr::ErrorLit(_)
        | Expr::Ref(_)
        | Expr::StructuredRef(_)
        | Expr::ReferenceUnion { .. }
        | Expr::ReferenceIntersection { .. }
        | Expr::SpillRef(_)
        | Expr::ExternalReference(_)
        | Expr::QualifiedName { .. }
        | Expr::Range { .. }
        | Expr::ImplicitIntersection(_)
        | Expr::Unary { .. }
        | Expr::Binary { .. }
        | Expr::Array(_)
        | Expr::Missing => Ok(CallableShadow::DefinitelyNonCallable),
    })
}

pub(in crate::calculation) fn direct_builtin_callable(expr: &Expr) -> Option<BuiltinCallable> {
    crate::calculation::stack::grow(|| match expr {
        Expr::BuiltinCallable(callable) => Some(*callable),
        Expr::Paren(inner) => direct_builtin_callable(inner),
        _ => None,
    })
}

fn call_builtin_callable(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    callable: BuiltinCallable,
    args: &[super::scope::ScopeValue],
) -> Value {
    let descriptor = descriptor::callable_descriptor(callable);
    match descriptor.evaluator() {
        Evaluator::Aggregate(function) => {
            aggregate::call_scope_values(engine, context, function, args)
        }
        Evaluator::Grouped(kernel::GroupedFunction::PercentOf) => {
            grouped::percent_of_scope_values(engine, context, args)
        }
        _ => unreachable!("BuiltinCallable descriptor must use a callable evaluator"),
    }
}

pub(in crate::calculation) fn builtin_aggregate_capability(
    callable: BuiltinCallable,
) -> Option<descriptor::AggregateCallableCapability> {
    descriptor::callable_descriptor(callable).aggregate_callable()
}

pub(in crate::calculation) use prepared_calls::prepared_argument_table;

pub(in crate::calculation) fn prepare_evaluator_arguments<'formula>(
    evaluator: Evaluator,
    args: &'formula [Expr],
) -> Option<Cow<'formula, [Expr]>> {
    let descriptor = descriptor::descriptors()
        .iter()
        .copied()
        .find(|descriptor| descriptor.evaluator() == evaluator)?;
    call_shape_is_valid(descriptor, args)
        .then(|| CallArguments::prepare(descriptor, args).expressions)
}

/// Whether a value argument of the function `evaluator` calls certainly holds an array value; see
/// [`elementwise::value_argument_holds_array_value`].
pub(in crate::calculation) fn evaluator_value_argument_holds_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    evaluator: Evaluator,
    args: &[Expr],
) -> bool {
    descriptor::descriptors()
        .iter()
        .copied()
        .find(|descriptor| descriptor.evaluator() == evaluator)
        .is_some_and(|descriptor| {
            elementwise::value_argument_holds_array_value(engine, context, descriptor, args)
        })
}

/// Whether `expr` may evaluate to more than one value; see [`elementwise::may_hold_array`].
pub(in crate::calculation) fn may_hold_array(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    expr: &Expr,
) -> bool {
    elementwise::may_hold_array(engine, context, expr)
}

pub(super) fn is_supported_function(name: &str) -> bool {
    descriptor::resolve(name).is_some()
}

pub(in crate::calculation) fn function_evaluator(name: &str) -> Option<Evaluator> {
    descriptor::resolve(name).map(FunctionDescriptor::evaluator)
}

pub(in crate::calculation) fn function_result_kind(name: &str) -> Option<FunctionResultKind> {
    descriptor::resolve(name).map(FunctionDescriptor::result_kind)
}

/// Whether a call to `name` with `args` returns a reference. `INDEX` whose indexes hold arrays
/// selects a reference per element, which is read as the values they hold instead, and `INDEX`
/// over an array value selects values (`INDEX({10,20,30},2)` is `20`).
pub(super) fn call_returns_reference(context: EvalContext<'_>, name: &str, args: &[Expr]) -> bool {
    descriptor::resolve(name).is_some_and(|descriptor| {
        descriptor.result_kind().returns_reference()
            && !(descriptor.evaluator() == Evaluator::Legacy(kernel::LegacyFunction::Index)
                && (index_arguments_hold_arrays(context, args)
                    || args.first().is_some_and(is_value_expression)))
    })
}

/// Whether a call to `IF` or `CHOOSE` with `args` may return a reference: one of its branches
/// may. With only value branches the call is a value without evaluating its condition or index.
pub(in crate::calculation) fn may_select_reference(args: &[Expr]) -> bool {
    args.iter().skip(1).any(may_be_reference)
}

/// The values of a call to `IF` or `CHOOSE` whose condition or index, already evaluated, holds
/// several values.
pub(in crate::calculation) fn selection_elements(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    expr: &Expr,
    selector: super::runtime::Array,
) -> Result<super::runtime::Array, ErrorKind> {
    match expr {
        Expr::Paren(inner) => selection_elements(engine, context, inner, selector),
        Expr::Call { name, args } => match function_evaluator(name) {
            Some(Evaluator::Legacy(kernel::LegacyFunction::If)) => {
                legacy::if_array_over(engine, context, args, selector)
            }
            Some(Evaluator::Lookup(kernel::LookupFunction::Choose)) => {
                lookup::choose_array_over(engine, context, args, selector)
            }
            _ => Err(ErrorKind::Value),
        },
        _ => Err(ErrorKind::Value),
    }
}

fn may_be_reference(expr: &Expr) -> bool {
    match expr {
        Expr::Paren(inner) => may_be_reference(inner),
        Expr::ErrorLit(_) | Expr::Missing => false,
        Expr::Call { name, args }
            if matches!(
                function_evaluator(name),
                Some(
                    Evaluator::Legacy(kernel::LegacyFunction::If)
                        | Evaluator::Lookup(kernel::LookupFunction::Choose)
                )
            ) =>
        {
            may_select_reference(args)
        }
        _ => !is_value_expression(expr),
    }
}

/// Whether `expr` evaluates to a value rather than a reference: a literal, an array constant, an
/// operator, or a call to a function that returns values.
fn is_value_expression(expr: &Expr) -> bool {
    match expr {
        Expr::Paren(inner) => is_value_expression(inner),
        Expr::Number(_)
        | Expr::Text(_)
        | Expr::Logical(_)
        | Expr::Array(_)
        | Expr::Unary { .. }
        | Expr::Binary { .. } => true,
        Expr::Call { name, .. } => descriptor::resolve(name).is_some_and(|descriptor| {
            matches!(
                descriptor.result_kind(),
                FunctionResultKind::Scalar | FunctionResultKind::Array
            )
        }),
        _ => false,
    }
}

/// Whether a row, column, or area index of an `INDEX` call certainly holds an array.
pub(in crate::calculation) fn index_arguments_hold_arrays(
    context: EvalContext<'_>,
    args: &[Expr],
) -> bool {
    args.iter()
        .skip(1)
        .any(|arg| elementwise::holds_array_value(context, arg))
}

pub(super) fn descriptor_sheet_span_policy(name: &str) -> Option<SheetSpanPolicy> {
    let normalized = normalize_name(name);
    descriptor::descriptor(&normalized).map(descriptor::FunctionDescriptor::sheet_span_policy)
}

pub(super) fn function_catalog() -> Vec<super::FunctionCatalogEntry> {
    let version = CompatibilityVersion::V0_1_27;
    let mut entries = descriptor::descriptors()
        .iter()
        .copied()
        .filter(|descriptor| {
            descriptor.is_in_public_catalog() && descriptor.minimum_version() <= version
        })
        .flat_map(|descriptor| {
            let arity = descriptor.call_contract().arity();
            let arity = (arity.minimum(), arity.maximum(), arity.step());
            let canonical = std::iter::once(super::FunctionCatalogEntry::new(
                descriptor.canonical_name().to_owned(),
                descriptor.canonical_name().to_owned(),
                false,
                descriptor.catalog_returns_array_for_version(version),
                descriptor.is_official(),
                arity,
            ));
            let aliases = descriptor.aliases().iter().map(move |alias| {
                debug_assert_eq!(alias.adapter(), descriptor::AliasAdapter::Canonical);
                super::FunctionCatalogEntry::new(
                    alias.name().to_owned(),
                    descriptor.canonical_name().to_owned(),
                    true,
                    descriptor.catalog_returns_array_for_version(version),
                    alias.is_official(),
                    arity,
                )
            });
            canonical.chain(aliases)
        })
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| left.name().cmp(right.name()));
    entries
}

pub(super) fn function_volatility(name: &str) -> Option<descriptor::Volatility> {
    descriptor::resolve(name).map(FunctionDescriptor::volatility)
}

/// Reports whether `name` is `CELL`, whose `"format"`, `"color"`, and `"parentheses"` read the
/// number format of the cell it names.
pub(super) fn function_reads_number_formats(name: &str) -> bool {
    function_evaluator(name) == Some(Evaluator::Information(kernel::InformationFunction::Cell))
}

/// Reports whether `name` is `SUBTOTAL` or `AGGREGATE`, which skip the rows a sheet hides.
pub(super) fn function_reads_hidden_rows(name: &str) -> bool {
    matches!(
        function_evaluator(name),
        Some(Evaluator::Aggregate(
            kernel::AggregateFunction::Subtotal | kernel::AggregateFunction::Aggregate
        ))
    )
}

pub(in crate::calculation) fn function_dependency_kind(name: &str) -> Option<DependencyKind> {
    descriptor::resolve(name).map(FunctionDescriptor::dependency_kind)
}

pub(super) fn normalize_name(name: &str) -> String {
    descriptor::normalize_name(name)
}

#[cfg(test)]
mod arity_tests;
#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{Expr, descriptor, normalize_name};

    #[test]
    fn descriptor_contract_prepares_defaults_and_enforces_boundaries() {
        let if_descriptor = descriptor::descriptor("IF").expect("IF descriptor");
        let if_args = vec![Expr::Logical(true), Expr::number(7.0)];
        let prepared = super::CallArguments::prepare(if_descriptor, &if_args);
        assert_eq!(prepared.as_slice().len(), 3);
        assert_eq!(prepared.as_slice()[2], Expr::Logical(false));

        let sumif_descriptor = descriptor::descriptor("SUMIF").expect("SUMIF descriptor");
        let criteria_range = Expr::Name("criteria_range".to_owned());
        let sumif_args = vec![criteria_range, Expr::Text(">0".to_owned())];
        let prepared = super::CallArguments::prepare(sumif_descriptor, &sumif_args);
        assert_eq!(prepared.as_slice(), sumif_args);

        let address_descriptor = descriptor::descriptor("ADDRESS").expect("ADDRESS descriptor");
        let address_args = vec![Expr::number(1.0), Expr::number(1.0)];
        let prepared = super::CallArguments::prepare(address_descriptor, &address_args);
        assert_eq!(prepared.as_slice().len(), 4);
        assert_eq!(prepared.as_slice()[2], Expr::number(1.0));
        assert_eq!(prepared.as_slice()[3], Expr::Logical(true));

        let indirect_descriptor = descriptor::descriptor("INDIRECT").expect("INDIRECT descriptor");
        let absent_style = vec![Expr::Text("A1".to_owned())];
        let prepared = super::CallArguments::prepare(indirect_descriptor, &absent_style);
        assert_eq!(prepared.as_slice()[1], Expr::Logical(true));
        let explicit_missing = vec![Expr::Text("A1".to_owned()), Expr::Missing];
        let prepared = super::CallArguments::prepare(indirect_descriptor, &explicit_missing);
        assert_eq!(prepared.as_slice()[1], Expr::Missing);

        let hyperlink = descriptor::descriptor("HYPERLINK").expect("HYPERLINK descriptor");
        let hyperlink_args = vec![Expr::number(123.0)];
        let prepared = super::CallArguments::prepare(hyperlink, &hyperlink_args);
        assert_eq!(prepared.as_slice(), hyperlink_args);

        let lookup = descriptor::descriptor("LOOKUP").expect("LOOKUP descriptor");
        let lookup_args = vec![Expr::number(2.0), Expr::Name("lookup_array".to_owned())];
        let prepared = super::CallArguments::prepare(lookup, &lookup_args);
        assert_eq!(prepared.as_slice(), lookup_args);

        let index = descriptor::descriptor("INDEX").expect("INDEX descriptor");
        assert!(super::call_shape_is_valid(
            index,
            &[
                Expr::Name("areas".to_owned()),
                Expr::number(1.0),
                Expr::number(1.0),
                Expr::number(2.0),
            ],
        ));
        let count_blank = descriptor::descriptor("COUNTBLANK").expect("COUNTBLANK descriptor");
        assert!(!super::call_shape_is_valid(
            count_blank,
            &[
                Expr::Name("left".to_owned()),
                Expr::Name("right".to_owned())
            ],
        ));
        let and_function = descriptor::descriptor("AND").expect("AND descriptor");
        assert!(!super::call_shape_is_valid(
            and_function,
            &vec![Expr::Logical(true); 256],
        ));

        for (name, maximum) in [
            ("SWITCH", 254_usize),
            ("CONCAT", 253),
            ("TEXTJOIN", 254),
            ("MAXIFS", 253),
            ("MINIFS", 253),
        ] {
            let descriptor = descriptor::descriptor(name).expect("registered descriptor");
            assert!(
                super::call_shape_is_valid(descriptor, &vec![Expr::number(1.0); maximum]),
                "{name} must accept its documented maximum",
            );
            assert!(
                !super::call_shape_is_valid(descriptor, &vec![Expr::number(1.0); maximum + 1]),
                "{name} must reject arguments above its documented maximum",
            );
        }
    }

    #[test]
    fn normalization_removes_composed_excel_storage_prefixes() {
        assert_eq!(normalize_name("_xlfn._xlws.FILTER"), "FILTER");
        assert_eq!(normalize_name("_xludf._xlfn.COVAR"), "COVARIANCE.P");
        assert_eq!(normalize_name("_XLWS._XLUDF._XLFN.SUM"), "SUM");
    }

    #[test]
    fn registry_names_are_unique_and_current_catalog_is_structurally_complete() {
        let kernels: BTreeSet<_> = descriptor::descriptors()
            .iter()
            .map(|descriptor| descriptor.canonical_name())
            .collect();
        assert_eq!(kernels.len(), descriptor::descriptors().len());
        assert!(kernels.contains("__XLUDF.DUMMYFUNCTION"));

        let aliases = descriptor::descriptors()
            .iter()
            .flat_map(|descriptor| descriptor.aliases())
            .map(|alias| alias.name())
            .collect::<BTreeSet<_>>();
        let alias_count = descriptor::descriptors()
            .iter()
            .map(|descriptor| descriptor.aliases().len())
            .sum::<usize>();
        assert_eq!(aliases.len(), alias_count);
        assert_eq!(aliases.len(), 34);
        assert!(aliases.is_disjoint(&kernels));
        assert!(
            descriptor::descriptors()
                .iter()
                .flat_map(|descriptor| descriptor.aliases())
                .all(|alias| descriptor::resolve(alias.name()).is_some())
        );

        let catalog = super::function_catalog();
        assert_eq!(catalog.len(), 498);
        assert_eq!(
            catalog.iter().filter(|entry| entry.is_official()).count(),
            497
        );
        assert!(
            catalog
                .windows(2)
                .all(|pair| pair[0].name() < pair[1].name())
        );
        assert_eq!(
            catalog
                .iter()
                .filter(|entry| entry.name() == "AREAS")
                .count(),
            1
        );
        assert_eq!(
            catalog
                .iter()
                .find(|entry| entry.name() == "COVAR")
                .map(|entry| entry.canonical_name()),
            Some("COVARIANCE.P")
        );
        for name in [
            "DATEVALUE",
            "NETWORKDAYS.INTL",
            "TIMEVALUE",
            "WORKDAY.INTL",
            "ARABIC",
            "DAVERAGE",
            "DCOUNT",
            "DCOUNTA",
            "DGET",
            "DMAX",
            "DMIN",
            "DPRODUCT",
            "DSTDEV",
            "DSTDEVP",
            "DSUM",
            "DVAR",
            "DVARP",
            "GROWTH",
            "LINEST",
            "LOGEST",
            "MINVERSE",
            "MUNIT",
            "ROMAN",
            "TREND",
        ] {
            assert!(catalog.iter().any(|entry| entry.name() == name), "{name}");
        }
        assert!(
            catalog
                .iter()
                .find(|entry| entry.name() == "XLOOKUP")
                .expect("XLOOKUP")
                .returns_array()
        );
        for name in [
            "BESSELI",
            "BESSELJ",
            "BESSELK",
            "BESSELY",
            "CONVERT",
            "COMPLEX",
            "IMABS",
            "IMARGUMENT",
            "IMCONJUGATE",
            "IMDIV",
            "IMEXP",
            "IMAGINARY",
            "IMLN",
            "IMPOWER",
            "IMPRODUCT",
            "IMREAL",
            "IMSQRT",
            "IMSUB",
            "IMSUM",
        ] {
            assert!(catalog.iter().any(|entry| entry.name() == name), "{name}");
        }
        for name in [
            "BETA.DIST",
            "BETA.INV",
            "BETADIST",
            "BETAINV",
            "BINOM.DIST",
            "BINOM.DIST.RANGE",
            "BINOM.INV",
            "BINOMDIST",
            "CRITBINOM",
            "GAMMA",
            "GAMMA.DIST",
            "GAMMA.INV",
            "GAMMADIST",
            "GAMMAINV",
            "GAMMALN",
            "GAMMALN.PRECISE",
            "HYPGEOM.DIST",
            "HYPGEOMDIST",
            "NEGBINOM.DIST",
            "NEGBINOMDIST",
        ] {
            assert!(catalog.iter().any(|entry| entry.name() == name), "{name}");
            assert!(
                catalog
                    .iter()
                    .find(|entry| entry.name() == name)
                    .is_some_and(|entry| !entry.returns_array()),
                "{name}",
            );
        }
        for name in [
            "ACCRINT",
            "ACCRINTM",
            "COUPDAYBS",
            "COUPDAYS",
            "COUPDAYSNC",
            "COUPNCD",
            "COUPNUM",
            "COUPPCD",
            "DISC",
            "DURATION",
            "INTRATE",
            "MDURATION",
            "ODDFPRICE",
            "ODDFYIELD",
            "ODDLPRICE",
            "ODDLYIELD",
            "PRICE",
            "PRICEDISC",
            "PRICEMAT",
            "RECEIVED",
            "TBILLEQ",
            "TBILLPRICE",
            "TBILLYIELD",
            "YIELD",
            "YIELDDISC",
            "YIELDMAT",
        ] {
            assert!(catalog.iter().any(|entry| entry.name() == name), "{name}");
        }
        for name in [
            "FREQUENCY",
            "GROWTH",
            "LINEST",
            "LOGEST",
            "MINVERSE",
            "MODE.MULT",
            "MUNIT",
            "RANDARRAY",
            "TREND",
        ] {
            assert!(
                catalog
                    .iter()
                    .find(|entry| entry.name() == name)
                    .is_some_and(|entry| entry.returns_array()),
                "{name}",
            );
        }
        for name in [
            "ASC",
            "DBCS",
            "FINDB",
            "FIXED",
            "KURT",
            "LEFTB",
            "LENB",
            "MIDB",
            "RAND",
            "RANDBETWEEN",
            "REPLACEB",
            "RIGHTB",
            "SEARCHB",
            "SKEW",
            "SKEW.P",
        ] {
            assert!(
                catalog
                    .iter()
                    .find(|entry| entry.name() == name)
                    .is_some_and(|entry| entry.is_official() && !entry.returns_array()),
                "{name}",
            );
        }
    }
}
