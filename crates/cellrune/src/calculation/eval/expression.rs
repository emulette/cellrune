use std::collections::BTreeSet;
use std::sync::Arc;

use super::{Engine, EvalContext, Selection};
use crate::calculation::ArithmeticSemantics;
use crate::calculation::ast::{BinaryOp, Expr};
use crate::calculation::coerce::to_number;
use crate::calculation::excel_digits::cancel_near_zero;
use crate::calculation::functions::{
    BuiltinCallable, CallableShadow, DynamicFunction, Evaluator, FunctionResultKind,
    call_function_array, call_function_evaluation, call_returns_reference, callable_call_scope,
    direct_builtin_callable, function_call_shape_is_valid, function_evaluator,
    function_result_kind, intrinsic_scope_value, invoke_scope_value, lambda_scope_value,
    let_scope_value, reduce_scope_value, selection_elements,
};
use crate::calculation::limits::CalculationLimitKind;
use crate::calculation::numeric_text::NumericText;
use crate::calculation::operators::{apply_binary, apply_unary, broadcast_shape, element_at};
use crate::calculation::runtime::{Array, ArrayExtent, Rect, ReferenceValue};
use crate::calculation::scope::{
    ArrayEvaluation, CallableValue, DefinedLambdaId, ScalarEvaluation, ScopeValue,
};
use crate::calculation::value::{ErrorKind, Value};

struct ArrayEvaluationContext {
    extent: Option<ArrayExtent>,
    visited_cells: u64,
}

impl ArrayEvaluationContext {
    const fn new(extent: Option<ArrayExtent>) -> Self {
        Self {
            extent,
            visited_cells: 0,
        }
    }

    fn charge(&mut self, engine: &Engine<'_>, cells: u64) -> Result<(), ErrorKind> {
        if self.extent.is_none() {
            return engine.ensure_array_cells(cells);
        }
        self.visited_cells = self
            .visited_cells
            .checked_add(cells)
            .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
        engine.ensure_array_cells(self.visited_cells)
    }
}

/// Where an operator stands in its formula. Excel corrects a near-zero cancellation only in the
/// addition or subtraction a formula ends with, unparenthesized: `=0.1+0.2-0.3` is `0`, while
/// `=(0.1+0.2-0.3)` and `=(0.1+0.2-0.3)*1` keep the residue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OperatorPlace {
    Root,
    Nested,
}

fn evaluate_binary(
    op: BinaryOp,
    left: &Value,
    right: &Value,
    max_text_length: u64,
    arithmetic: ArithmeticSemantics,
    numeric_text: NumericText,
    place: OperatorPlace,
) -> Value {
    let excel_rules = matches!(arithmetic, ArithmeticSemantics::ExcelNearZero);
    let value = apply_binary(op, left, right, max_text_length, excel_rules, numeric_text);
    match (op, place, value) {
        // The operands are read as the operator read them, so text that reads as a number cancels
        // too: `=0.1+0.2-"0.3"` is `0` (Mac Excel 16.114).
        (BinaryOp::Add | BinaryOp::Subtract, OperatorPlace::Root, Value::Number(result))
            if excel_rules =>
        {
            match (
                to_number(left, numeric_text),
                to_number(right, numeric_text),
            ) {
                (Ok(left), Ok(right)) => Value::Number(cancel_near_zero(left, right, result)),
                _ => Value::Number(result),
            }
        }
        (_, _, value) => value,
    }
}

/// Whether `expr` is the unparenthesized addition or subtraction Excel corrects at a formula's root.
fn is_root_sum(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Binary {
            op: BinaryOp::Add | BinaryOp::Subtract,
            ..
        }
    )
}

fn scope_error(kind: ErrorKind) -> ScopeValue {
    ScopeValue::Scalar(ScalarEvaluation::new(Value::Error(kind)))
}

fn scope_from_array(evaluated: ArrayEvaluation) -> ScopeValue {
    if evaluated.array.is_scalar() {
        ScopeValue::Scalar(ScalarEvaluation::new(evaluated.array.data[0].clone()))
    } else {
        ScopeValue::Array(Arc::new(evaluated))
    }
}

impl Engine<'_> {
    pub(in crate::calculation) fn eval_scope_value(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
    ) -> ScopeValue {
        let context = context.enter(expr);
        crate::calculation::stack::grow(|| match expr {
            Expr::Missing => ScopeValue::Missing,
            Expr::Paren(inner) => self.eval_scope_value(context, inner),
            Expr::Name(name) => self.eval_name_scope_value(context, name, None),
            Expr::QualifiedName { .. } => self.resolve_named_expr(context, expr).map_or_else(
                || scope_error(ErrorKind::Name),
                |(id, named)| self.eval_definition_scope_value(context, id, named),
            ),
            Expr::ExternalReference(reference) if reference.this_workbook_name().is_some() => {
                self.resolve_named_expr(context, expr).map_or_else(
                    || scope_error(ErrorKind::Name),
                    |(id, named)| self.eval_definition_scope_value(context, id, named),
                )
            }
            Expr::BuiltinCallable(callable) => {
                self.eval_name_scope_value(context, callable.canonical_name(), Some(*callable))
            }
            Expr::Ref(_)
            | Expr::StructuredRef(_)
            | Expr::SpillRef(_)
            | Expr::ReferenceUnion { .. }
            | Expr::ReferenceIntersection { .. }
            | Expr::Range { .. } => self
                .resolve_reference_value_expr(context, expr)
                .map_or_else(scope_error, ScopeValue::Reference),
            Expr::Call { name, args } => {
                if let Some(scoped) = callable_call_scope(self, context, name, args) {
                    return scoped;
                }
                if function_evaluator(name).is_some() && !function_call_shape_is_valid(name, args) {
                    return scope_error(ErrorKind::Value);
                }
                match function_evaluator(name) {
                    Some(Evaluator::Dynamic(DynamicFunction::Let)) => {
                        let_scope_value(self, context, args)
                    }
                    Some(Evaluator::Dynamic(DynamicFunction::Lambda)) => {
                        lambda_scope_value(context, args, None)
                    }
                    Some(Evaluator::Dynamic(DynamicFunction::Reduce)) => {
                        reduce_scope_value(self, context, args).unwrap_or_else(scope_error)
                    }
                    _ if call_returns_reference(context, name, args) => self
                        .resolve_reference_value_expr(context, expr)
                        .map_or_else(scope_error, ScopeValue::Reference),
                    // `IF` and `CHOOSE` take the place of the branch they select, a reference
                    // when it is one, so a binding keeps `IF(TRUE,A1)` a reference.
                    _ => match self.selection(context, name, args) {
                        Some(Ok(Selection::Branch(branch))) => {
                            self.eval_scope_value(context, branch)
                        }
                        Some(Ok(Selection::Elements(selector))) => {
                            selection_elements(self, context, expr, selector)
                                .map(ArrayEvaluation::new)
                                .map_or_else(scope_error, scope_from_array)
                        }
                        Some(Err(_)) | None => self
                            .eval_array_evaluation(context, expr)
                            .map_or_else(scope_error, scope_from_array),
                    },
                }
            }
            Expr::Invoke { callee, args } => invoke_expr_scope_value(self, context, callee, args),
            _ => self
                .eval_array_evaluation(context, expr)
                .map_or_else(scope_error, |evaluated| {
                    if matches!(expr, Expr::Array(_)) {
                        ScopeValue::Array(Arc::new(evaluated))
                    } else {
                        scope_from_array(evaluated)
                    }
                }),
        })
    }

    pub(in crate::calculation) fn scalar_from_scope(
        &self,
        context: EvalContext<'_>,
        scoped: &ScopeValue,
    ) -> ScalarEvaluation {
        match scoped {
            ScopeValue::Missing => ScalarEvaluation::new(Value::Blank),
            ScopeValue::Scalar(evaluated) => evaluated.clone(),
            ScopeValue::Array(evaluated) => ScalarEvaluation::new(
                evaluated
                    .array
                    .data
                    .first()
                    .cloned()
                    .unwrap_or(Value::Error(ErrorKind::Value)),
            ),
            ScopeValue::Reference(reference) => {
                self.eval_reference_value_scalar(context, reference.clone())
            }
            ScopeValue::Callable(_) => ScalarEvaluation::new(Value::Error(ErrorKind::Value)),
        }
    }

    /// Evaluates the root of a cell or defined-name formula to one value, correcting a root sum
    /// that cancels to near zero as Excel does.
    pub(in crate::calculation) fn eval_final_scalar(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
    ) -> ScalarEvaluation {
        if let Expr::Binary { op, left, right } = expr
            && is_root_sum(expr)
        {
            let context = context.enter(expr);
            return crate::calculation::stack::grow(|| {
                ScalarEvaluation::new(evaluate_binary(
                    *op,
                    &self.eval_scalar(context, left),
                    &self.eval_scalar(context, right),
                    self.options.limits().max_text_length(),
                    self.arithmetic_semantics(),
                    self.numeric_text(),
                    OperatorPlace::Root,
                ))
            });
        }
        self.eval_final_scalar_unparenthesized(context, expr)
    }

    fn eval_final_scalar_unparenthesized(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
    ) -> ScalarEvaluation {
        let context = context.enter(expr);
        crate::calculation::stack::grow(|| {
            if let Expr::Paren(inner) = expr {
                return self.eval_final_scalar_unparenthesized(context, inner);
            }
            let may_return_callable = match expr {
                Expr::Name(_)
                | Expr::QualifiedName { .. }
                | Expr::BuiltinCallable(_)
                | Expr::Invoke { .. } => true,
                Expr::ExternalReference(reference) => reference.this_workbook_name().is_some(),
                Expr::Call { name, .. } => {
                    function_result_kind(name).is_some_and(|kind| {
                        matches!(
                            kind,
                            FunctionResultKind::Callable | FunctionResultKind::Contextual
                        )
                    }) || context.binding(name).is_some()
                        || self
                            .resolve_name_expr_with_id_in_context(context, name)
                            .is_some()
                }
                _ => false,
            };
            if may_return_callable {
                return match self.eval_scope_value(context, expr) {
                    ScopeValue::Callable(_) => ScalarEvaluation::new(Value::Error(ErrorKind::Calc)),
                    scoped => self.scalar_from_scope(context, &scoped),
                };
            }
            self.eval_scalar_evaluation(context, expr)
        })
    }

    fn eval_reference_value_scalar(
        &self,
        context: EvalContext<'_>,
        reference: ReferenceValue,
    ) -> ScalarEvaluation {
        if reference.has_sheet_span() {
            return ScalarEvaluation::new(Value::Error(ErrorKind::Value));
        }
        let rect = match reference.single_rect() {
            Ok(rect) => rect,
            Err(kind) => return ScalarEvaluation::new(Value::Error(kind)),
        };
        let Ok(rect) = self.implicit_intersection_rect(context, rect) else {
            return ScalarEvaluation::new(Value::Error(ErrorKind::Value));
        };
        self.scalar_reference_cell(context, rect)
            .unwrap_or_else(|kind| ScalarEvaluation::new(Value::Error(kind)))
    }

    fn eval_name_scope_value(
        &self,
        context: EvalContext<'_>,
        name: &str,
        builtin: Option<BuiltinCallable>,
    ) -> ScopeValue {
        if let Some(value) = self.eval_name_shadow_scope_value(context, name) {
            return value;
        }
        builtin.map_or_else(
            || scope_error(ErrorKind::Name),
            |callable| ScopeValue::Callable(CallableValue::Builtin(callable)),
        )
    }

    pub(in crate::calculation) fn eval_name_shadow_scope_value(
        &self,
        context: EvalContext<'_>,
        name: &str,
    ) -> Option<ScopeValue> {
        if let Some(value) = context.binding(name) {
            return Some(value.clone());
        }
        self.resolve_name_expr_with_id_in_context(context, name)
            .map(|(id, named)| self.eval_definition_scope_value(context, id, named))
    }

    /// Evaluates the formula of the defined name `id` in its own scope, or reads its LAMBDA.
    fn eval_definition_scope_value(
        &self,
        context: EvalContext<'_>,
        id: DefinedLambdaId,
        named: &Expr,
    ) -> ScopeValue {
        if crate::calculation::lambda::definition(named).is_some() {
            return lambda_scope_value(context, &named_lambda_args(named), Some(id));
        }
        let _active_name = match context.enter_defined_name(self.calculation_limits()) {
            Ok(active) => active,
            Err(kind) => return scope_error(kind),
        };
        let context = context
            .without_bindings()
            .with_defined_name_scope(Some(id.scope()));
        // A defined name's formula is a root of its own.
        if is_root_sum(named) {
            self.eval_final_array(context, named)
                .map_or_else(scope_error, scope_from_array)
        } else {
            self.eval_scope_value(context, named)
        }
    }

    pub(in crate::calculation) fn eval_callable_name_shadow_scope_value(
        &self,
        context: EvalContext<'_>,
        name: &str,
    ) -> Option<ScopeValue> {
        if let Some(value) = context.binding(name) {
            return Some(value.clone());
        }
        self.resolve_name_expr_with_id_in_context(context, name)?;
        match self.callable_shadow_for_name(context.sheet(), context.defined_name_scope(), name) {
            CallableShadow::CyclicNonCallable => Some(scope_error(ErrorKind::Value)),
            CallableShadow::DefinitelyNonCallable
            | CallableShadow::Callable(_)
            | CallableShadow::Unknown => self.eval_name_shadow_scope_value(context, name),
            CallableShadow::Unshadowed => None,
        }
    }

    pub(in crate::calculation) fn eval_callable_argument_scope_value(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
    ) -> Result<ScopeValue, ErrorKind> {
        let context = context.enter(expr);
        crate::calculation::stack::grow(|| match expr {
            Expr::Paren(inner) => self.eval_callable_argument_scope_value(context, inner),
            Expr::Ref(_)
            | Expr::StructuredRef(_)
            | Expr::SpillRef(_)
            | Expr::ReferenceUnion { .. }
            | Expr::ReferenceIntersection { .. }
            | Expr::Range { .. } => self
                .resolve_reference_value_expr(context, expr)
                .map(ScopeValue::Reference),
            Expr::Call { name, args }
                if context.binding(name).is_none()
                    && self
                        .resolve_name_expr_with_id_in_context(context, name)
                        .is_none()
                    && call_returns_reference(context, name, args) =>
            {
                self.resolve_reference_value_expr(context, expr)
                    .map(ScopeValue::Reference)
            }
            _ => Ok(self.eval_scope_value(context, expr)),
        })
    }

    fn eval_implicit_intersection(&self, context: EvalContext<'_>, expr: &Expr) -> Value {
        let context = context.enter(expr);
        crate::calculation::stack::grow(|| match expr {
            Expr::Paren(inner) | Expr::ImplicitIntersection(inner) => {
                self.eval_implicit_intersection(context, inner)
            }
            Expr::Ref(_)
            | Expr::StructuredRef(_)
            | Expr::SpillRef(_)
            | Expr::ReferenceUnion { .. }
            | Expr::ReferenceIntersection { .. }
            | Expr::Range { .. } => self
                .resolve_reference_value_expr(context, expr)
                .and_then(ReferenceValue::into_single_rect)
                .and_then(|rect| self.implicit_intersection_rect(context, rect))
                .and_then(|rect| self.scalar_reference_cell(context, rect))
                .map_or_else(Value::Error, |evaluated| evaluated.value),
            Expr::Name(_) | Expr::QualifiedName { .. } | Expr::ExternalReference(_)
                if expr.is_defined_name_use() =>
            {
                match self.resolve_named_expr(context, expr) {
                    Some((id, named)) => {
                        match context.enter_defined_name(self.calculation_limits()) {
                            Ok(_active_name) => self.eval_implicit_intersection(
                                context
                                    .without_bindings()
                                    .with_defined_name_scope(Some(id.scope())),
                                named,
                            ),
                            Err(kind) => Value::Error(kind),
                        }
                    }
                    None => Value::Error(ErrorKind::Name),
                }
            }
            Expr::Call { name, args } => {
                if let Some(scoped) = callable_call_scope(self, context, name, args) {
                    return self.scalar_from_scope(context, &scoped).value;
                }
                if call_returns_reference(context, name, args) {
                    return self
                        .resolve_rect_expr(context, expr)
                        .and_then(|rect| self.implicit_intersection_rect(context, rect))
                        .and_then(|rect| self.scalar_reference_cell(context, rect))
                        .map_or_else(Value::Error, |evaluated| evaluated.value);
                }
                self.eval_array(context, expr)
                    .map_or_else(Value::Error, |array| {
                        array
                            .data
                            .into_iter()
                            .next()
                            .unwrap_or(Value::Error(ErrorKind::Value))
                    })
            }
            _ => self
                .eval_array(context, expr)
                .map_or_else(Value::Error, |array| {
                    array
                        .data
                        .into_iter()
                        .next()
                        .unwrap_or(Value::Error(ErrorKind::Value))
                }),
        })
    }

    pub fn eval_scalar(&self, context: EvalContext<'_>, expr: &Expr) -> Value {
        match self.eval_scalar_evaluation(context, expr).value {
            Value::Logical(_) if context.rejects_logicals() => Value::Error(ErrorKind::Value),
            value => value,
        }
    }

    pub(in crate::calculation) fn eval_scalar_evaluation(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
    ) -> ScalarEvaluation {
        let context = context.enter(expr);
        crate::calculation::stack::grow(|| match expr {
            Expr::Number(number) => ScalarEvaluation::new(Value::Number(number.value())),
            Expr::Text(text) => ScalarEvaluation::new(Value::Text(text.clone())),
            Expr::Logical(logical) => ScalarEvaluation::new(Value::Logical(*logical)),
            Expr::ErrorLit(kind) => ScalarEvaluation::new(Value::Error(*kind)),
            Expr::ExternalReference(reference) if reference.this_workbook_name().is_none() => {
                ScalarEvaluation::new(Value::Error(ErrorKind::Unsupported))
            }
            Expr::Missing => ScalarEvaluation::new(Value::Blank),
            Expr::Paren(inner) => self.eval_scalar_evaluation(context, inner),
            Expr::ImplicitIntersection(inner) => {
                self.eval_implicit_intersection_scalar(context, inner)
            }
            // Outside an array context an array constant stands for its first element, as Mac
            // Excel 16.114 reads `LEN({"a","bb"})` in a formula that is not an array formula as
            // `LEN("a")`.
            Expr::Array(rows) => {
                let cols = rows.first().map_or(0, Vec::len);
                match rows.first().and_then(|row| row.first()) {
                    Some(first) if rows.iter().all(|row| row.len() == cols) => {
                        self.eval_scalar_evaluation(context, first)
                    }
                    _ => ScalarEvaluation::new(Value::Error(ErrorKind::Value)),
                }
            }
            Expr::Name(name) if context.binding(name).is_some() => self.scalar_from_scope(
                context,
                context.binding(name).expect("binding presence checked"),
            ),
            Expr::Name(_) | Expr::QualifiedName { .. } | Expr::ExternalReference(_) => match self
                .resolve_named_expr(context, expr)
            {
                Some((id, named)) => match context.enter_defined_name(self.calculation_limits()) {
                    Ok(_active_name) => self.eval_final_scalar(
                        context
                            .without_bindings()
                            .with_defined_name_scope(Some(id.scope())),
                        named,
                    ),
                    Err(kind) => ScalarEvaluation::new(Value::Error(kind)),
                },
                None => ScalarEvaluation::new(Value::Error(ErrorKind::Name)),
            },
            Expr::BuiltinCallable(_) => {
                let scoped = self.eval_scope_value(context, expr);
                self.scalar_from_scope(context, &scoped)
            }
            Expr::Ref(_)
            | Expr::StructuredRef(_)
            | Expr::SpillRef(_)
            | Expr::ReferenceUnion { .. }
            | Expr::ReferenceIntersection { .. }
            | Expr::Range { .. } => self.eval_reference_scalar(context, expr),
            Expr::Call { name, args } => {
                if let Some(scoped) = callable_call_scope(self, context, name, args) {
                    return self.scalar_from_scope(context, &scoped);
                }
                if call_returns_reference(context, name, args) {
                    self.eval_reference_scalar(context, expr)
                } else {
                    call_function_evaluation(self, context, name, args)
                }
            }
            Expr::Invoke { callee, args } => self.scalar_from_scope(
                context,
                &invoke_expr_scope_value(self, context, callee, args),
            ),
            Expr::Unary { op, operand } => ScalarEvaluation::new(apply_unary(
                *op,
                &self.eval_scalar(context, operand),
                self.numeric_text(),
            )),
            Expr::Binary { op, left, right } => ScalarEvaluation::new(evaluate_binary(
                *op,
                &self.eval_scalar(context, left),
                &self.eval_scalar(context, right),
                self.options.limits().max_text_length(),
                self.arithmetic_semantics(),
                self.numeric_text(),
                OperatorPlace::Nested,
            )),
        })
    }

    /// Resolves the operand of an `@` (implicit intersection) operator down to one scalar.
    ///
    /// The operand may be wrapped in parentheses or in another `@` — Excel round-trips
    /// `_xlfn.SINGLE((A1:A5))` into exactly that shape — so those unwrap before the operand kind
    /// decides the intersection. Dispatching without unwrapping first would silently treat
    /// `=@(A1:A5)` as "the array's first element" instead of intersecting it.
    fn eval_implicit_intersection_scalar(
        &self,
        context: EvalContext<'_>,
        operand: &Expr,
    ) -> ScalarEvaluation {
        let context = context.enter(operand);
        crate::calculation::stack::grow(|| match operand {
            Expr::Paren(inner) | Expr::ImplicitIntersection(inner) => {
                self.eval_implicit_intersection_scalar(context, inner)
            }
            Expr::Name(name) if context.binding(name).is_some() => self.scalar_from_scope(
                context,
                context.binding(name).expect("binding presence checked"),
            ),
            Expr::Ref(_)
            | Expr::StructuredRef(_)
            | Expr::SpillRef(_)
            | Expr::ReferenceUnion { .. }
            | Expr::ReferenceIntersection { .. }
            | Expr::Range { .. }
            | Expr::Name(_) => self.eval_reference_scalar(context, operand),
            Expr::Call { name, args } => {
                if let Some(scoped) = callable_call_scope(self, context, name, args) {
                    return self.scalar_from_scope(context, &scoped);
                }
                if call_returns_reference(context, name, args) {
                    self.eval_reference_scalar(context, operand)
                } else {
                    self.first_array_value(context, operand)
                }
            }
            _ => self.first_array_value(context, operand),
        })
    }

    fn first_array_value(&self, context: EvalContext<'_>, expr: &Expr) -> ScalarEvaluation {
        let mut evaluated = match self.eval_array_evaluation(context, expr) {
            Ok(evaluated) => evaluated,
            Err(kind) => return ScalarEvaluation::new(Value::Error(kind)),
        };
        ScalarEvaluation::new(
            evaluated
                .array
                .data
                .drain(..)
                .next()
                .unwrap_or(Value::Error(ErrorKind::Value)),
        )
    }

    fn eval_reference_scalar(&self, context: EvalContext<'_>, expr: &Expr) -> ScalarEvaluation {
        let reference = match self.resolve_reference_value_expr(context, expr) {
            Ok(reference) => reference,
            Err(_) => {
                return ScalarEvaluation::new(self.eval_implicit_intersection(context, expr));
            }
        };
        if reference.has_sheet_span() {
            return ScalarEvaluation::new(Value::Error(ErrorKind::Value));
        }
        let rect = match reference.into_single_rect() {
            Ok(rect) => rect,
            Err(kind) => return ScalarEvaluation::new(Value::Error(kind)),
        };
        let rect = match self.implicit_intersection_rect(context, rect) {
            Ok(rect) => rect,
            Err(kind) => return ScalarEvaluation::new(Value::Error(kind)),
        };
        self.scalar_reference_cell(context, rect)
            .unwrap_or_else(|kind| ScalarEvaluation::new(Value::Error(kind)))
    }

    fn scalar_reference_cell(
        &self,
        context: EvalContext<'_>,
        rect: Rect,
    ) -> Result<ScalarEvaluation, ErrorKind> {
        let cell = (rect.sheet, rect.row_start, rect.col_start);
        Ok(ScalarEvaluation::new(
            self.read_reference_cell(context, cell)?,
        ))
    }

    pub fn eval_array(&self, context: EvalContext<'_>, expr: &Expr) -> Result<Array, ErrorKind> {
        self.eval_array_evaluation(context, expr)
            .map(|evaluated| evaluated.array)
    }

    /// Reads `rect` as an array, as [`Self::eval_array`] reads a reference to it.
    pub(in crate::calculation) fn reference_array(
        &self,
        context: EvalContext<'_>,
        rect: Rect,
    ) -> Result<Array, ErrorKind> {
        let extent = rect
            .whole_rows
            .then(|| ArrayExtent::new(self.whole_column_row_end(&rect)));
        self.array_evaluation_from_rect(context, rect, &mut ArrayEvaluationContext::new(extent))
            .map(|evaluated| evaluated.array)
    }

    pub(in crate::calculation) fn eval_array_evaluation(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
    ) -> Result<ArrayEvaluation, ErrorKind> {
        let context = context.enter(expr);
        let extent = self.array_extent(
            context.without_reference_work_charge(),
            expr,
            &mut BTreeSet::new(),
        );
        let mut evaluation = ArrayEvaluationContext::new(extent);
        self.eval_array_evaluation_at_extent(context, expr, &mut evaluation)
    }

    fn eval_array_evaluation_at_extent(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
        evaluation: &mut ArrayEvaluationContext,
    ) -> Result<ArrayEvaluation, ErrorKind> {
        let context = context.enter(expr);
        crate::calculation::stack::grow(|| match expr {
            Expr::Paren(inner) => self.eval_array_evaluation_at_extent(context, inner, evaluation),
            Expr::ImplicitIntersection(inner) => Ok(ArrayEvaluation::scalar(
                self.eval_implicit_intersection_scalar(context, inner),
            )),
            Expr::Name(name) if context.binding(name).is_some() => self.array_from_scope(
                context,
                context.binding(name).expect("binding presence checked"),
                evaluation,
            ),
            Expr::Name(_) | Expr::QualifiedName { .. } | Expr::ExternalReference(_)
                if expr.is_defined_name_use() =>
            {
                match self.resolve_named_expr(context, expr) {
                    Some((id, named)) => {
                        let _active_name = context.enter_defined_name(self.calculation_limits())?;
                        let context = context
                            .without_bindings()
                            .with_defined_name_scope(Some(id.scope()));
                        // A defined name's formula is a root of its own.
                        match named {
                            Expr::Binary { op, left, right } if is_root_sum(named) => self
                                .binary_array(
                                    context,
                                    *op,
                                    left,
                                    right,
                                    evaluation,
                                    OperatorPlace::Root,
                                ),
                            _ => self.eval_array_evaluation_at_extent(context, named, evaluation),
                        }
                    }
                    None => Err(ErrorKind::Name),
                }
            }
            Expr::Ref(_)
            | Expr::StructuredRef(_)
            | Expr::SpillRef(_)
            | Expr::ReferenceUnion { .. }
            | Expr::ReferenceIntersection { .. }
            | Expr::Range { .. } => {
                let reference = self.resolve_reference_value_expr(context, expr)?;
                if reference.has_sheet_span() {
                    return Err(ErrorKind::Value);
                }
                let rect = reference.into_single_rect()?;
                self.array_evaluation_from_rect(context, rect, evaluation)
            }
            Expr::Array(rows) => {
                let cols = rows.first().map_or(0, Vec::len);
                if rows.is_empty() || cols == 0 || rows.iter().any(|row| row.len() != cols) {
                    return Err(ErrorKind::Value);
                }
                let cell_count = (rows.len() as u64) * (cols as u64);
                evaluation.charge(self, cell_count)?;
                let data = rows
                    .iter()
                    .flat_map(|row| row.iter().map(|value| self.eval_scalar(context, value)))
                    .collect();
                Ok(ArrayEvaluation::new(Array {
                    rows: rows.len() as u32,
                    cols: cols as u32,
                    data,
                }))
            }
            Expr::Binary { op, left, right } => {
                self.binary_array(context, *op, left, right, evaluation, OperatorPlace::Nested)
            }
            Expr::Unary { op, operand } => {
                let operand = self.eval_array_evaluation_at_extent(context, operand, evaluation)?;
                let (rows, cols) = (operand.array.rows, operand.array.cols);
                let cells = u64::from(rows)
                    .checked_mul(u64::from(cols))
                    .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
                evaluation.charge(self, cells)?;
                let data = operand
                    .array
                    .data
                    .into_iter()
                    .map(|value| apply_unary(*op, &value, self.numeric_text()))
                    .collect();
                Ok(ArrayEvaluation::new(Array { rows, cols, data }))
            }
            Expr::Invoke { callee, args } => {
                let scoped = invoke_expr_scope_value(self, context, callee, args);
                let evaluated = self.array_from_scope(context, &scoped, evaluation)?;
                if evaluation.extent.is_some() {
                    let cells = u64::from(evaluated.array.rows)
                        .checked_mul(u64::from(evaluated.array.cols))
                        .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
                    evaluation.charge(self, cells)?;
                }
                Ok(evaluated)
            }
            Expr::Call { name, args } => {
                if let Some(scoped) = callable_call_scope(self, context, name, args) {
                    let evaluated = self.array_from_scope(context, &scoped, evaluation)?;
                    if evaluation.extent.is_some() {
                        let cells = u64::from(evaluated.array.rows)
                            .checked_mul(u64::from(evaluated.array.cols))
                            .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
                        evaluation.charge(self, cells)?;
                    }
                    return Ok(evaluated);
                }
                if let Some(scoped) = intrinsic_scope_value(self, context, name, args) {
                    return self.array_from_scope(context, &scoped, evaluation);
                }
                if let Some(result) = call_function_array(self, context, name, args) {
                    let evaluated = result?;
                    if evaluation.extent.is_some() {
                        let cells = u64::from(evaluated.array.rows)
                            .checked_mul(u64::from(evaluated.array.cols))
                            .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
                        evaluation.charge(self, cells)?;
                    }
                    Ok(evaluated)
                } else if call_returns_reference(context, name, args) {
                    // `OFFSET` and `INDIRECT` give the cells of the reference they return, as a
                    // written reference does.
                    let reference = self.resolve_reference_value_expr(context, expr)?;
                    if reference.has_sheet_span() {
                        return Err(ErrorKind::Value);
                    }
                    let rect = reference.into_single_rect()?;
                    self.array_evaluation_from_rect(context, rect, evaluation)
                } else {
                    Ok(ArrayEvaluation::scalar(call_function_evaluation(
                        self, context, name, args,
                    )))
                }
            }
            _ => Ok(ArrayEvaluation::scalar(
                self.eval_scalar_evaluation(context, expr),
            )),
        })
    }

    /// Applies a binary operator element by element across the broadcast shape of its operands.
    fn binary_array(
        &self,
        context: EvalContext<'_>,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        evaluation: &mut ArrayEvaluationContext,
        place: OperatorPlace,
    ) -> Result<ArrayEvaluation, ErrorKind> {
        let left = self.eval_array_evaluation_at_extent(context, left, evaluation)?;
        let right = self.eval_array_evaluation_at_extent(context, right, evaluation)?;
        let (rows, cols) = broadcast_shape(&left.array, &right.array)?;
        let cells = u64::from(rows)
            .checked_mul(u64::from(cols))
            .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
        evaluation.charge(self, cells)?;
        let mut data = Vec::with_capacity(cells as usize);
        for row in 0..rows {
            for column in 0..cols {
                data.push(evaluate_binary(
                    op,
                    element_at(&left.array, row, column),
                    element_at(&right.array, row, column),
                    self.options.limits().max_text_length(),
                    self.arithmetic_semantics(),
                    self.numeric_text(),
                    place,
                ));
            }
        }
        Ok(ArrayEvaluation::new(Array { rows, cols, data }))
    }

    fn array_from_scope(
        &self,
        context: EvalContext<'_>,
        scoped: &ScopeValue,
        evaluation: &mut ArrayEvaluationContext,
    ) -> Result<ArrayEvaluation, ErrorKind> {
        match scoped {
            ScopeValue::Missing => Ok(ArrayEvaluation::scalar(ScalarEvaluation::new(Value::Blank))),
            ScopeValue::Scalar(evaluated) => Ok(ArrayEvaluation::scalar(evaluated.clone())),
            ScopeValue::Array(evaluated) => Ok(evaluated.as_ref().clone()),
            ScopeValue::Reference(reference) => {
                if reference.has_sheet_span() {
                    return Err(ErrorKind::Value);
                }
                let rect = reference.clone().into_single_rect()?;
                self.array_evaluation_from_rect(context, rect, evaluation)
            }
            ScopeValue::Callable(_) => Ok(ArrayEvaluation::scalar(ScalarEvaluation::new(
                Value::Error(ErrorKind::Value),
            ))),
        }
    }

    /// Evaluates the root of a formula to an array, correcting each element of a root sum that
    /// cancels to near zero as Excel does (`={0.1,1}+0.2-0.3` spills `0` and
    /// `0.8999999999999999`).
    pub(in crate::calculation) fn eval_final_array(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
    ) -> Result<ArrayEvaluation, ErrorKind> {
        if let Expr::Binary { op, left, right } = expr
            && is_root_sum(expr)
        {
            let context = context.enter(expr);
            let extent = self.array_extent(
                context.without_reference_work_charge(),
                expr,
                &mut BTreeSet::new(),
            );
            let mut evaluation = ArrayEvaluationContext::new(extent);
            return crate::calculation::stack::grow(|| {
                self.binary_array(
                    context,
                    *op,
                    left,
                    right,
                    &mut evaluation,
                    OperatorPlace::Root,
                )
            });
        }
        self.eval_final_array_unparenthesized(context, expr)
    }

    fn eval_final_array_unparenthesized(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
    ) -> Result<ArrayEvaluation, ErrorKind> {
        let context = context.enter(expr);
        crate::calculation::stack::grow(|| {
            if let Expr::Paren(inner) = expr {
                return self.eval_final_array_unparenthesized(context, inner);
            }
            let may_return_callable = match expr {
                Expr::BuiltinCallable(_) | Expr::Invoke { .. } => true,
                Expr::Name(name) => {
                    context.binding(name).is_some()
                        || self
                            .resolve_name_expr_with_id_in_context(context, name)
                            .is_some()
                }
                Expr::QualifiedName { .. } | Expr::ExternalReference(_) => {
                    self.resolve_named_expr(context, expr).is_some()
                }
                Expr::Call { name, .. } => {
                    function_result_kind(name).is_some_and(|kind| {
                        matches!(
                            kind,
                            FunctionResultKind::Callable | FunctionResultKind::Contextual
                        )
                    }) || context.binding(name).is_some()
                        || self
                            .resolve_name_expr_with_id_in_context(context, name)
                            .is_some()
                }
                _ => false,
            };
            if may_return_callable {
                return match self.eval_scope_value(context, expr) {
                    ScopeValue::Callable(_) => Ok(ArrayEvaluation::scalar(ScalarEvaluation::new(
                        Value::Error(ErrorKind::Calc),
                    ))),
                    scoped => self.array_from_scope_value(context, &scoped),
                };
            }
            self.eval_array_evaluation(context, expr)
        })
    }

    pub(in crate::calculation) fn array_from_scope_value(
        &self,
        context: EvalContext<'_>,
        scoped: &ScopeValue,
    ) -> Result<ArrayEvaluation, ErrorKind> {
        self.array_from_scope(context, scoped, &mut ArrayEvaluationContext::new(None))
    }

    pub(in crate::calculation) fn array_from_rect(
        &self,
        context: EvalContext<'_>,
        source: &Expr,
        rect: Rect,
    ) -> Result<Array, ErrorKind> {
        let extent = self.array_extent(context, source, &mut BTreeSet::new());
        self.array_evaluation_from_rect(context, rect, &mut ArrayEvaluationContext::new(extent))
            .map(|evaluated| evaluated.array)
    }

    fn array_evaluation_from_rect(
        &self,
        context: EvalContext<'_>,
        rect: Rect,
        evaluation: &mut ArrayEvaluationContext,
    ) -> Result<ArrayEvaluation, ErrorKind> {
        if rect.is_single_cell() {
            let cell = (rect.sheet, rect.row_start, rect.col_start);
            return Ok(ArrayEvaluation::scalar(ScalarEvaluation::new(
                self.read_reference_cell(context, cell)?,
            )));
        }
        let row_end = if rect.whole_rows {
            evaluation
                .extent
                .ok_or(ErrorKind::Unsupported)?
                .row_end()
                .min(rect.row_end)
        } else {
            rect.row_end
        };
        let rows = if row_end < rect.row_start {
            0
        } else {
            u64::from(row_end - rect.row_start) + 1
        };
        let cells = rows
            .checked_mul(rect.width())
            .ok_or(ErrorKind::ResourceLimit(CalculationLimitKind::ArrayCells))?;
        evaluation.charge(self, cells)?;
        let mut data = Vec::with_capacity(cells as usize);
        if row_end >= rect.row_start {
            let populated_row_end = self.populated_row_end(&rect);
            let mut stored = self.rect_cells(&rect, populated_row_end.min(row_end));
            for row in rect.row_start..=row_end {
                for column in rect.col_start..=rect.col_end {
                    data.push(if row > populated_row_end {
                        self.read_blank_reference_cell(context)?
                    } else {
                        self.read_stored_reference_cell(
                            context,
                            (rect.sheet, row, column),
                            stored.at(row, column),
                        )?
                    });
                }
            }
        }
        Ok(ArrayEvaluation::new(Array {
            rows: rows as u32,
            cols: rect.width() as u32,
            data,
        }))
    }

    fn array_extent(
        &self,
        context: EvalContext<'_>,
        expr: &Expr,
        names: &mut BTreeSet<DefinedLambdaId>,
    ) -> Option<ArrayExtent> {
        let context = context.enter(expr);
        crate::calculation::stack::grow(|| match expr {
            Expr::Paren(inner) | Expr::Unary { operand: inner, .. } => {
                self.array_extent(context, inner, names)
            }
            Expr::Binary { left, right, .. } => match (
                self.array_extent(context, left, names),
                self.array_extent(context, right, names),
            ) {
                (Some(left), Some(right)) => Some(left.merged(right)),
                (Some(extent), None) | (None, Some(extent)) => Some(extent),
                (None, None) => None,
            },
            Expr::Ref(_)
            | Expr::StructuredRef(_)
            | Expr::SpillRef(_)
            | Expr::ReferenceUnion { .. }
            | Expr::ReferenceIntersection { .. }
            | Expr::Range { .. } => self
                .resolve_reference_value_expr(context, expr)
                .ok()
                .and_then(|reference| self.array_extent_from_reference(&reference)),
            Expr::Name(name) if context.binding(name).is_some() => {
                match context.binding(name).expect("binding presence checked") {
                    ScopeValue::Reference(reference) => self.array_extent_from_reference(reference),
                    ScopeValue::Missing
                    | ScopeValue::Scalar(_)
                    | ScopeValue::Array(_)
                    | ScopeValue::Callable(_) => None,
                }
            }
            Expr::Name(_) | Expr::QualifiedName { .. } | Expr::ExternalReference(_) => {
                let (id, named) = self.resolve_named_expr(context, expr)?;
                if !names.insert(id.clone()) {
                    return None;
                }
                self.array_extent(
                    context
                        .without_bindings()
                        .with_defined_name_scope(Some(id.scope())),
                    named,
                    names,
                )
            }
            Expr::BuiltinCallable(callable) => {
                let name = callable.canonical_name();
                if let Some(binding) = context.binding(name) {
                    return match binding {
                        ScopeValue::Reference(reference) => {
                            self.array_extent_from_reference(reference)
                        }
                        ScopeValue::Missing
                        | ScopeValue::Scalar(_)
                        | ScopeValue::Array(_)
                        | ScopeValue::Callable(_) => None,
                    };
                }
                let (id, named) = self.resolve_name_expr_with_id_in_context(context, name)?;
                if !names.insert(id.clone()) {
                    return None;
                }
                self.array_extent(
                    context
                        .without_bindings()
                        .with_defined_name_scope(Some(id.scope())),
                    named,
                    names,
                )
            }
            Expr::Call { name, args }
                if context.binding(name).is_none()
                    && self
                        .resolve_name_expr_with_id_in_context(context, name)
                        .is_none()
                    && call_returns_reference(context, name, args) =>
            {
                self.resolve_reference_value_expr(context, expr)
                    .ok()
                    .and_then(|reference| self.array_extent_from_reference(&reference))
            }
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Logical(_)
            | Expr::ErrorLit(_)
            | Expr::Missing
            | Expr::ImplicitIntersection(_)
            | Expr::Array(_)
            | Expr::Call { .. }
            | Expr::Invoke { .. } => None,
        })
    }

    fn array_extent_from_reference(&self, reference: &ReferenceValue) -> Option<ArrayExtent> {
        reference
            .rects()
            .filter(|rect| rect.whole_rows)
            .map(|rect| ArrayExtent::new(self.whole_column_row_end(&rect)))
            .reduce(ArrayExtent::merged)
    }
}

fn named_lambda_args(expr: &Expr) -> Vec<Expr> {
    let Expr::Call { args, .. } = expr else {
        return Vec::new();
    };
    args.clone()
}

fn invoke_expr_scope_value(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    callee: &Expr,
    args: &[Expr],
) -> ScopeValue {
    let value = direct_builtin_callable(callee).map_or_else(
        || engine.eval_scope_value(context, callee),
        |callable| {
            engine
                .eval_callable_name_shadow_scope_value(context, callable.canonical_name())
                .unwrap_or(ScopeValue::Callable(CallableValue::Builtin(callable)))
        },
    );
    invoke_scope_value(engine, context, value, args)
}
