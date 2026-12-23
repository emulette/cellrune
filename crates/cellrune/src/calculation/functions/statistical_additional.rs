use super::super::ast::Expr;
use super::super::coerce::to_logical;
use super::super::eval::{Engine, EvalContext};
use super::super::sheet_span::SheetSpanPolicy;
use super::super::value::{ErrorKind, Value};
use super::array_common::poll_cancellation;
use super::kernel::StatisticalAdditionalFunction;
use super::moments::{NumericMoments, VarianceKind};
use super::special_functions::{
    LARGE_SHAPE, gamma_density_large_shape, ln_gamma, regularized_gamma_q, standard_normal_density,
    standard_normal_lower,
};
use super::statistical::{numeric_arguments, numeric_arguments_with_policy, variance_value};
use super::util::{ExcelSum, collect_argument_values_with_policy, required_number};

pub(super) fn call(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    function: StatisticalAdditionalFunction,
    args: &[Expr],
) -> Value {
    match function {
        StatisticalAdditionalFunction::AveDev => {
            deviation_aggregate(engine, context, args, DeviationAggregate::Average)
        }
        StatisticalAdditionalFunction::DevSq => {
            deviation_aggregate(engine, context, args, DeviationAggregate::SumOfSquares)
        }
        StatisticalAdditionalFunction::AverageA => {
            aggregate_a(engine, context, args, AggregateA::Average)
        }
        StatisticalAdditionalFunction::MaxA => {
            aggregate_a(engine, context, args, AggregateA::Maximum)
        }
        StatisticalAdditionalFunction::MinA => {
            aggregate_a(engine, context, args, AggregateA::Minimum)
        }
        StatisticalAdditionalFunction::GeoMean => mean(engine, context, args, Mean::Geometric),
        StatisticalAdditionalFunction::HarMean => mean(engine, context, args, Mean::Harmonic),
        StatisticalAdditionalFunction::VarP => population_variance(engine, context, args, false),
        StatisticalAdditionalFunction::StDevP => population_variance(engine, context, args, true),
        StatisticalAdditionalFunction::VarA => {
            variance_a(engine, context, args, VarianceKind::Sample, false)
        }
        StatisticalAdditionalFunction::StDevA => {
            variance_a(engine, context, args, VarianceKind::Sample, true)
        }
        StatisticalAdditionalFunction::VarPA => {
            variance_a(engine, context, args, VarianceKind::Population, false)
        }
        StatisticalAdditionalFunction::StDevPA => {
            variance_a(engine, context, args, VarianceKind::Population, true)
        }
        StatisticalAdditionalFunction::Fisher => fisher(engine, context, args, false),
        StatisticalAdditionalFunction::FisherInv => fisher(engine, context, args, true),
        StatisticalAdditionalFunction::Standardize => standardize(engine, context, args),
        StatisticalAdditionalFunction::Phi => {
            normal_helper(engine, context, args, NormalHelper::Density)
        }
        StatisticalAdditionalFunction::Gauss => {
            normal_helper(engine, context, args, NormalHelper::Gauss)
        }
        StatisticalAdditionalFunction::NormDist => normal_distribution(engine, context, args),
        StatisticalAdditionalFunction::ExponDist => exponential_distribution(engine, context, args),
        StatisticalAdditionalFunction::PoissonDist => poisson_distribution(engine, context, args),
        StatisticalAdditionalFunction::Skew => shape(engine, context, args, Shape::SampleSkewness),
        StatisticalAdditionalFunction::SkewP => {
            shape(engine, context, args, Shape::PopulationSkewness)
        }
        StatisticalAdditionalFunction::Kurt => shape(engine, context, args, Shape::SampleKurtosis),
    }
}

/// The standardized third and fourth moments Microsoft documents for SKEW, SKEW.P, and KURT.
#[derive(Debug, Clone, Copy)]
enum Shape {
    /// SKEW: n / ((n − 1)(n − 2)) · Σ((x − mean) / s)³ with the sample standard deviation s.
    SampleSkewness,
    /// SKEW.P: Σ((x − mean) / σ)³ / n with the population standard deviation σ.
    PopulationSkewness,
    /// KURT: n(n + 1) / ((n − 1)(n − 2)(n − 3)) · Σ((x − mean) / s)⁴ − 3(n − 1)² / ((n − 2)(n − 3)).
    SampleKurtosis,
}

/// Collects numbers as the sample statistics do, then standardizes each one around the stable
/// mean. Fewer than three values (four for KURT) or a zero standard deviation is `#DIV/0!`.
fn shape(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr], shape: Shape) -> Value {
    let numbers = match numeric_arguments(engine, context, args) {
        Ok(numbers) => numbers,
        Err(kind) => return Value::Error(kind),
    };
    let minimum = match shape {
        Shape::SampleSkewness | Shape::PopulationSkewness => 3,
        Shape::SampleKurtosis => 4,
    };
    if numbers.len() < minimum {
        return Value::Error(ErrorKind::Div0);
    }
    let moments = match NumericMoments::collect_with_work(numbers.iter().copied(), || {
        poll_cancellation(context)?;
        engine.charge_function_iterations(context, 1)
    }) {
        Ok(moments) => moments,
        Err(kind) => return Value::Error(kind),
    };
    let variance_kind = match shape {
        Shape::PopulationSkewness => VarianceKind::Population,
        Shape::SampleSkewness | Shape::SampleKurtosis => VarianceKind::Sample,
    };
    let (mean, deviation) = match moments
        .mean()
        .and_then(|mean| Ok((mean, moments.variance(variance_kind)?.sqrt())))
    {
        Ok(statistics) => statistics,
        Err(kind) => return Value::Error(kind),
    };
    if deviation == 0.0 {
        return Value::Error(ErrorKind::Div0);
    }
    let power = match shape {
        Shape::SampleSkewness | Shape::PopulationSkewness => 3,
        Shape::SampleKurtosis => 4,
    };
    let mut total = 0.0;
    for number in &numbers {
        if let Err(kind) =
            poll_cancellation(context).and_then(|()| engine.charge_function_iterations(context, 1))
        {
            return Value::Error(kind);
        }
        total += ((number - mean) / deviation).powi(power);
    }
    let n = numbers.len() as f64;
    finite(match shape {
        Shape::SampleSkewness => n / ((n - 1.0) * (n - 2.0)) * total,
        Shape::PopulationSkewness => total / n,
        Shape::SampleKurtosis => {
            n * (n + 1.0) / ((n - 1.0) * (n - 2.0) * (n - 3.0)) * total
                - 3.0 * (n - 1.0) * (n - 1.0) / ((n - 2.0) * (n - 3.0))
        }
    })
}

#[derive(Debug, Clone, Copy)]
enum DeviationAggregate {
    Average,
    SumOfSquares,
}

fn deviation_aggregate(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    aggregate: DeviationAggregate,
) -> Value {
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    let numbers = match numeric_arguments(engine, context, args) {
        Ok(numbers) if !numbers.is_empty() => numbers,
        Ok(_) => return Value::Error(ErrorKind::Num),
        Err(kind) => return Value::Error(kind),
    };
    let mean = numbers.iter().sum::<f64>() / numbers.len() as f64;
    let total = numbers
        .iter()
        .map(|number| {
            (number - mean).abs().powi(match aggregate {
                DeviationAggregate::Average => 1,
                DeviationAggregate::SumOfSquares => 2,
            })
        })
        .sum::<f64>();
    finite(match aggregate {
        DeviationAggregate::Average => total / numbers.len() as f64,
        DeviationAggregate::SumOfSquares => total,
    })
}

#[derive(Debug, Clone, Copy)]
enum AggregateA {
    Average,
    Maximum,
    Minimum,
}

fn aggregate_a(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    aggregate: AggregateA,
) -> Value {
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    let numbers = match numbers_a(engine, context, args) {
        Ok(numbers) => numbers,
        Err(kind) => return Value::Error(kind),
    };
    match aggregate {
        AggregateA::Average if numbers.is_empty() => Value::Error(ErrorKind::Div0),
        AggregateA::Average => {
            let mut total = ExcelSum::correcting_final_cancellation(engine);
            for number in &numbers {
                total.add(*number);
            }
            finite(total.total() / numbers.len() as f64)
        }
        AggregateA::Maximum => Value::Number(numbers.into_iter().reduce(f64::max).unwrap_or(0.0)),
        AggregateA::Minimum => Value::Number(numbers.into_iter().reduce(f64::min).unwrap_or(0.0)),
    }
}

/// Collects the values of the *A statistics: logical values count as 1 or 0, text typed directly
/// as an argument must read as a number, text inside references and arrays counts as 0, and blanks are
/// skipped.
fn numbers_a(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Vec<f64>, ErrorKind> {
    let values = collect_argument_values_with_policy(
        engine,
        context,
        args,
        SheetSpanPolicy::CollectAcrossSheets,
    )?;
    let mut numbers = Vec::new();
    for item in values {
        match item.value {
            Value::Number(number) => numbers.push(number),
            Value::Logical(logical) => numbers.push(if logical { 1.0 } else { 0.0 }),
            Value::Text(text) if !item.from_collection => {
                numbers.push(
                    engine
                        .numeric_text()
                        .number(&text)
                        .ok_or(ErrorKind::Value)?,
                );
            }
            Value::Text(_) => numbers.push(0.0),
            Value::Error(kind) => return Err(kind),
            Value::Blank => {}
        }
    }
    Ok(numbers)
}

fn variance_a(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    kind: VarianceKind,
    square_root: bool,
) -> Value {
    match numbers_a(engine, context, args) {
        Ok(numbers) => variance_value(engine, context, numbers, kind, square_root),
        Err(kind) => Value::Error(kind),
    }
}

/// FISHER(x) = atanh(x) for −1 < x < 1, and its inverse FISHERINV(y) = tanh(y).
fn fisher(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr], inverse: bool) -> Value {
    let [argument] = args else {
        return Value::Error(ErrorKind::Value);
    };
    match required_number(engine, context, argument) {
        Ok(y) if inverse => Value::Number(y.tanh()),
        Ok(x) if x > -1.0 && x < 1.0 => Value::Number(x.atanh()),
        Ok(_) => Value::Error(ErrorKind::Num),
        Err(kind) => Value::Error(kind),
    }
}

#[derive(Debug, Clone, Copy)]
enum Mean {
    Geometric,
    Harmonic,
}

fn mean(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr], mean: Mean) -> Value {
    if args.is_empty() {
        return Value::Error(ErrorKind::Value);
    }
    let numbers = match numeric_arguments(engine, context, args) {
        Ok(numbers) if !numbers.is_empty() => numbers,
        Ok(_) if matches!(mean, Mean::Harmonic) => return Value::Error(ErrorKind::NA),
        Ok(_) => return Value::Error(ErrorKind::Num),
        Err(kind) => return Value::Error(kind),
    };
    if numbers.iter().any(|number| *number <= 0.0) {
        return Value::Error(ErrorKind::Num);
    }
    let result = match mean {
        Mean::Geometric => {
            (numbers.iter().map(|number| number.ln()).sum::<f64>() / numbers.len() as f64).exp()
        }
        Mean::Harmonic => {
            numbers.len() as f64 / numbers.iter().map(|number| number.recip()).sum::<f64>()
        }
    };
    finite(result)
}

fn population_variance(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    square_root: bool,
) -> Value {
    match numeric_arguments_with_policy(engine, context, args, SheetSpanPolicy::CollectAcrossSheets)
    {
        Ok(numbers) => variance_value(
            engine,
            context,
            numbers,
            VarianceKind::Population,
            square_root,
        ),
        Err(kind) => Value::Error(kind),
    }
}

fn standardize(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() != 3 {
        return Value::Error(ErrorKind::Value);
    }
    let values = match args
        .iter()
        .map(|expr| required_number(engine, context, expr))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    if values[2] <= 0.0 {
        Value::Error(ErrorKind::Num)
    } else {
        finite((values[0] - values[1]) / values[2])
    }
}

#[derive(Debug, Clone, Copy)]
enum NormalHelper {
    Density,
    Gauss,
}

fn normal_helper(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    helper: NormalHelper,
) -> Value {
    if args.len() != 1 {
        return Value::Error(ErrorKind::Value);
    }
    let value = match required_number(engine, context, &args[0]) {
        Ok(value) => value,
        Err(kind) => return Value::Error(kind),
    };
    Value::Number(match helper {
        NormalHelper::Density => standard_normal_density(value),
        NormalHelper::Gauss => standard_normal_lower(value) - 0.5,
    })
}

fn normal_distribution(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() != 4 {
        return Value::Error(ErrorKind::Value);
    }
    let x = match required_number(engine, context, &args[0]) {
        Ok(value) => value,
        Err(kind) => return Value::Error(kind),
    };
    let mean = match required_number(engine, context, &args[1]) {
        Ok(value) => value,
        Err(kind) => return Value::Error(kind),
    };
    let deviation = match required_number(engine, context, &args[2]) {
        Ok(value) if value > 0.0 => value,
        Ok(_) => return Value::Error(ErrorKind::Num),
        Err(kind) => return Value::Error(kind),
    };
    let cumulative = match to_logical(&engine.eval_scalar(context, &args[3])) {
        Ok(value) => value,
        Err(kind) => return Value::Error(kind),
    };
    let standardized = (x - mean) / deviation;
    Value::Number(if cumulative {
        standard_normal_lower(standardized)
    } else {
        standard_normal_density(standardized) / deviation
    })
}

fn exponential_distribution(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() != 3 {
        return Value::Error(ErrorKind::Value);
    }
    let x = match required_number(engine, context, &args[0]) {
        Ok(value) if value >= 0.0 => value,
        Ok(_) => return Value::Error(ErrorKind::Num),
        Err(kind) => return Value::Error(kind),
    };
    let rate = match required_number(engine, context, &args[1]) {
        Ok(value) if value > 0.0 => value,
        Ok(_) => return Value::Error(ErrorKind::Num),
        Err(kind) => return Value::Error(kind),
    };
    let cumulative = match to_logical(&engine.eval_scalar(context, &args[2])) {
        Ok(value) => value,
        Err(kind) => return Value::Error(kind),
    };
    Value::Number(if cumulative {
        1.0 - (-rate * x).exp()
    } else {
        rate * (-rate * x).exp()
    })
}

fn poisson_distribution(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() != 3 {
        return Value::Error(ErrorKind::Value);
    }
    let events = match required_number(engine, context, &args[0]) {
        Ok(value) if value >= 0.0 => value.trunc(),
        Ok(_) => return Value::Error(ErrorKind::Num),
        Err(kind) => return Value::Error(kind),
    };
    let mean = match required_number(engine, context, &args[1]) {
        Ok(value) if value >= 0.0 => value,
        Ok(_) => return Value::Error(ErrorKind::Num),
        Err(kind) => return Value::Error(kind),
    };
    let cumulative = match to_logical(&engine.eval_scalar(context, &args[2])) {
        Ok(value) => value,
        Err(kind) => return Value::Error(kind),
    };
    // A zero mean puts all probability on zero events.
    if mean == 0.0 {
        return Value::Number(if cumulative || events == 0.0 {
            1.0
        } else {
            0.0
        });
    }
    // P(X <= k) is the upper regularized gamma Q(k + 1, mean), and the mass function is evaluated
    // in log space, so neither underflows exp(-mean) nor iterates once per event.
    let result = if cumulative {
        regularized_gamma_q(events + 1.0, mean, || {
            poll_cancellation(context)?;
            engine.charge_function_iterations(context, 1)
        })
    } else if events + 1.0 >= LARGE_SHAPE {
        // The mass at k is the gamma density of shape k + 1 at the mean.
        Ok(gamma_density_large_shape(events + 1.0, mean))
    } else {
        ln_gamma(events + 1.0)
            .map(|log_factorial| (events * mean.ln() - mean - log_factorial).exp())
    };
    match result {
        Ok(probability) => finite(probability),
        Err(kind) => Value::Error(kind),
    }
}

fn finite(number: f64) -> Value {
    if number.is_finite() {
        Value::Number(number)
    } else {
        Value::Error(ErrorKind::Num)
    }
}
