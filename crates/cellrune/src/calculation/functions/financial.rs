use super::super::FinancialSolverSemantics;
use super::super::ast::Expr;
use super::super::eval::{Engine, EvalContext};
use super::super::sheet_span::SheetSpanPolicy;
use super::super::value::{ErrorKind, Value};
use super::array_common::poll_cancellation;
use super::calendar::date_from_serial;
use super::kernel::FinancialFunction;
use super::util::{
    ExcelSum, collect_argument_values_with_counter, collect_argument_values_with_policy,
    required_number,
};

pub(super) fn call(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    function: FinancialFunction,
    args: &[Expr],
) -> Value {
    match function {
        FinancialFunction::Pmt => pmt(engine, context, args),
        FinancialFunction::Fv => fv(engine, context, args),
        FinancialFunction::Pv => pv(engine, context, args),
        FinancialFunction::Nper => nper(engine, context, args),
        FinancialFunction::Ipmt => ipmt(engine, context, args),
        FinancialFunction::Ppmt => ppmt(engine, context, args),
        FinancialFunction::Npv => npv(engine, context, args),
        FinancialFunction::Irr => irr(engine, context, args),
        FinancialFunction::Xirr => xirr(engine, context, args),
        FinancialFunction::Rate => rate(engine, context, args),
        FinancialFunction::Sln => sln(engine, context, args),
        FinancialFunction::Syd => syd(engine, context, args),
        FinancialFunction::Db => db(engine, context, args),
        FinancialFunction::Ddb => ddb(engine, context, args),
        FinancialFunction::Xnpv => xnpv(engine, context, args),
    }
}

fn pmt(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 3 || args.len() > 5 {
        return Value::Error(ErrorKind::Value);
    }
    let values = match scalar_arguments(engine, context, args, 5) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    financial_value(payment(
        values[0],
        values[1],
        values[2],
        values[3],
        payment_timing(values[4]),
    ))
}

/// The `type` argument of the time-value functions: any number but 0 puts payments at the start of
/// their periods (Windows Excel 16.0.20326).
fn payment_timing(payment_type: f64) -> f64 {
    if payment_type == 0.0 { 0.0 } else { 1.0 }
}

fn fv(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 3 || args.len() > 5 {
        return Value::Error(ErrorKind::Value);
    }
    let values = match scalar_arguments(engine, context, args, 5) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let (rate, periods, payment, present, payment_type) = (
        values[0],
        values[1],
        values[2],
        values[3],
        payment_timing(values[4]),
    );
    if rate == -1.0 && periods <= 0.0 {
        return Value::Error(zero_growth_error(periods));
    }
    let result = if rate == 0.0 {
        -(present + payment * periods)
    } else {
        let power = (1.0 + rate).powf(periods);
        -(present * power + payment * (1.0 + rate * payment_type) * (power - 1.0) / rate)
    };
    financial_value(result)
}

/// The error of dividing by zero growth, at a rate of -1, over `periods`: Excel does not define 0
/// to the power of 0.
fn zero_growth_error(periods: f64) -> ErrorKind {
    if periods == 0.0 {
        ErrorKind::Num
    } else {
        ErrorKind::Div0
    }
}

fn pv(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 3 || args.len() > 5 {
        return Value::Error(ErrorKind::Value);
    }
    let values = match scalar_arguments(engine, context, args, 5) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let (rate, periods, payment, future, payment_type) = (
        values[0],
        values[1],
        values[2],
        values[3],
        payment_timing(values[4]),
    );
    if rate == -1.0 {
        return Value::Error(zero_growth_error(periods));
    }
    let result = if rate == 0.0 {
        -future - payment * periods
    } else {
        let power = (1.0 + rate).powf(periods);
        -(future + payment * (1.0 + rate * payment_type) * (power - 1.0) / rate) / power
    };
    financial_value(result)
}

fn nper(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 3 || args.len() > 5 {
        return Value::Error(ErrorKind::Value);
    }
    let values = match scalar_arguments(engine, context, args, 5) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let (rate, payment, present, future, payment_type) = (
        values[0],
        values[1],
        values[2],
        values[3],
        payment_timing(values[4]),
    );
    if rate <= -1.0 {
        return Value::Error(ErrorKind::Num);
    }
    // Excel divides by the logarithm of 1 + rate, which rounds to 1 at a rate this small.
    if rate != 0.0 && 1.0 + rate == 1.0 {
        return Value::Error(ErrorKind::Div0);
    }
    let result = if rate == 0.0 {
        if payment == 0.0 {
            return Value::Error(ErrorKind::Div0);
        }
        -(present + future) / payment
    } else {
        let adjusted_payment = payment * (1.0 + rate * payment_type) / rate;
        ((adjusted_payment - future) / (present + adjusted_payment)).ln() / (1.0 + rate).ln()
    };
    financial_value(result)
}

fn ipmt(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    match period_arguments(engine, context, args) {
        Ok(values) => interest_payment(&values),
        Err(kind) => Value::Error(kind),
    }
}

/// Evaluates the `rate, per, nper, pv, [fv], [type]` arguments of `IPMT` and `PPMT` once.
fn period_arguments(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Vec<f64>, ErrorKind> {
    if args.len() < 4 || args.len() > 6 {
        return Err(ErrorKind::Value);
    }
    let mut values = scalar_arguments(engine, context, args, 6)?;
    values[5] = payment_timing(values[5]);
    Ok(values)
}

fn interest_payment(values: &[f64]) -> Value {
    let (rate, period, periods, present, future, payment_type) = (
        values[0], values[1], values[2], values[3], values[4], values[5],
    );
    // Excel takes a fraction of a period past the last one.
    if period < 1.0 || period >= periods + 1.0 || periods <= 0.0 {
        return Value::Error(ErrorKind::Num);
    }
    if rate == 0.0 || (payment_type != 0.0 && period == 1.0) {
        return Value::Number(0.0);
    }
    let payment = payment(rate, periods, present, future, payment_type);
    if !payment.is_finite() {
        return Value::Error(ErrorKind::Num);
    }
    let balance = if payment_type == 0.0 {
        let growth = growth(rate, period - 1.0);
        present * (1.0 + growth) + payment * growth / rate
    } else {
        // A payment at the start of a period pays the interest of the period before it, on the
        // balance left after the payment before, as LibreOffice's `ScGetIpmt` reads it.
        let growth = growth(rate, period - 2.0);
        present * (1.0 + growth) + payment * (1.0 + rate) * growth / rate + payment
    };
    financial_value(-balance * rate)
}

fn ppmt(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    let values = match period_arguments(engine, context, args) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let interest = interest_payment(&values);
    let Value::Number(interest) = interest else {
        return interest;
    };
    match financial_value(payment(
        values[0], values[2], values[3], values[4], values[5],
    )) {
        Value::Number(payment) => financial_value(payment - interest),
        other => other,
    }
}

fn npv(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 2 {
        return Value::Error(ErrorKind::Value);
    }
    let rate = match required_number(engine, context, &args[0]) {
        Ok(rate) if rate != -1.0 => rate,
        Ok(_) => return Value::Error(ErrorKind::Div0),
        Err(kind) => return Value::Error(kind),
    };
    let cashflows = match numeric_cashflows(engine, context, &args[1..]) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    // Excel does not correct a near-zero total of discounted cashflows: `NPV(0,0.1,0.2,-0.3)` keeps
    // its residue.
    let mut total = ExcelSum::plain();
    for (index, cashflow) in cashflows.into_iter().enumerate() {
        let Ok(period) = i32::try_from(index + 1) else {
            return Value::Error(ErrorKind::Num);
        };
        total.add(cashflow / (1.0 + rate).powi(period));
    }
    financial_value(total.total())
}

fn irr(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.is_empty() || args.len() > 2 {
        return Value::Error(ErrorKind::Value);
    }
    let cashflows = match numeric_cashflows(engine, context, &args[..1]) {
        Ok(values)
            if values.iter().any(|value| *value > 0.0)
                && values.iter().any(|value| *value < 0.0) =>
        {
            values
        }
        Ok(_) => return Value::Error(ErrorKind::Num),
        Err(kind) => return Value::Error(kind),
    };
    let guess = match args.get(1) {
        Some(expr) => match required_number(engine, context, expr) {
            Ok(number) => number,
            Err(kind) => return Value::Error(kind),
        },
        None => 0.1,
    };
    solve_newton(
        engine,
        SolverFunction::Irr,
        cashflows.len(),
        guess,
        |rate| log_value_ratio(&cashflows, rate),
    )
}

/// The logarithm of the present value of the receipts over that of the payments at `rate`, and its
/// derivative. It is zero where the net present value is, but close to a straight line in the rate,
/// so Newton's method reaches the rate of a long loan within Excel's budget: the net present value
/// itself is nearly flat far from its root.
fn log_value_ratio(cashflows: &[f64], rate: f64) -> (f64, f64) {
    let base = 1.0 + rate;
    let (mut received, mut received_slope) = (0.0, 0.0);
    let (mut paid, mut paid_slope) = (0.0, 0.0);
    for (period, cashflow) in cashflows.iter().enumerate() {
        let value = cashflow.abs() / base.powi(period as i32);
        let slope = -(period as f64) * value / base;
        if *cashflow > 0.0 {
            received += value;
            received_slope += slope;
        } else {
            paid += value;
            paid_slope += slope;
        }
    }
    (
        (received / paid).ln(),
        received_slope / received - paid_slope / paid,
    )
}

fn xirr(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 2 || args.len() > 3 {
        return Value::Error(ErrorKind::Value);
    }
    let (cashflows, dates) = match dated_cashflows(engine, context, &args[..2], true) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let start_date = dates[0];

    let guess = match args.get(2) {
        Some(expr) => match required_number(engine, context, expr) {
            Ok(number) => number,
            Err(kind) => return Value::Error(kind),
        },
        None => 0.1,
    };
    solve_newton(
        engine,
        SolverFunction::Xirr,
        cashflows.len(),
        guess,
        |rate| {
            let base = 1.0 + rate;
            let mut value = 0.0;
            let mut derivative = 0.0;
            for (cashflow, date) in cashflows.iter().zip(&dates) {
                let years = (*date - start_date) / 365.0;
                value += cashflow / base.powf(years);
                if years != 0.0 {
                    derivative -= years * cashflow / base.powf(years + 1.0);
                }
            }
            (value, derivative)
        },
    )
}

fn dated_cashflows(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    require_opposing_signs: bool,
) -> Result<(Vec<f64>, Vec<f64>), ErrorKind> {
    let mut visited_cells = 0_u64;
    let cashflow_items = collect_argument_values_with_counter(
        engine,
        context,
        std::slice::from_ref(&args[0]),
        &mut visited_cells,
    )?;
    let date_items = collect_argument_values_with_counter(
        engine,
        context,
        std::slice::from_ref(&args[1]),
        &mut visited_cells,
    )?;
    if cashflow_items.is_empty() || cashflow_items.len() != date_items.len() {
        return Err(ErrorKind::Num);
    }

    let mut cashflows = Vec::with_capacity(cashflow_items.len());
    for item in cashflow_items {
        poll_cancellation(context)?;
        match item.value {
            Value::Number(number) => cashflows.push(number),
            Value::Error(kind) => return Err(kind),
            Value::Blank | Value::Text(_) | Value::Logical(_) => {
                return Err(ErrorKind::Value);
            }
        }
    }
    if require_opposing_signs
        && (!cashflows.iter().any(|value| *value > 0.0)
            || !cashflows.iter().any(|value| *value < 0.0))
    {
        return Err(ErrorKind::Num);
    }

    let mut dates = Vec::with_capacity(date_items.len());
    for item in date_items {
        poll_cancellation(context)?;
        let date = match item.value {
            Value::Number(number) => number.trunc(),
            Value::Error(kind) => return Err(kind),
            Value::Blank | Value::Text(_) | Value::Logical(_) => {
                return Err(ErrorKind::Value);
            }
        };
        if date_from_serial(date, engine.date_system()).is_none() {
            return Err(ErrorKind::Value);
        }
        dates.push(date);
    }
    let start_date = dates[0];
    if dates.iter().any(|date| *date < start_date) {
        return Err(ErrorKind::Num);
    }

    Ok((cashflows, dates))
}

fn xnpv(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    let [rate, _, _] = args else {
        return Value::Error(ErrorKind::Value);
    };
    let result = (|| {
        let rate = required_number(engine, context, rate)?;
        let (cashflows, dates) = dated_cashflows(engine, context, &args[1..], false)?;
        if rate == -1.0 {
            return Err(ErrorKind::Num);
        }
        let base = 1.0 + rate;
        let start = dates[0];
        let mut value = 0.0;
        for (cashflow, date) in cashflows.iter().zip(&dates) {
            poll_cancellation(context)?;
            engine.charge_function_iterations(context, 1)?;
            value += cashflow / base.powf((date - start) / 365.0);
        }
        Ok(value)
    })();
    match result {
        Ok(number) => financial_value(number),
        Err(kind) => Value::Error(kind),
    }
}

fn rate(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 3 || args.len() > 6 {
        return Value::Error(ErrorKind::Value);
    }
    let values = match scalar_arguments(engine, context, args, 6) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let (periods, payment, present, future, payment_type, guess) = (
        values[0],
        values[1],
        values[2],
        values[3],
        payment_timing(values[4]),
        if args.len() == 6 { values[5] } else { 0.1 },
    );
    let balance = |rate: f64| {
        let growth = growth(rate, periods);
        let factor = if rate == 0.0 { periods } else { growth / rate };
        present * (1.0 + growth) + payment * (1.0 + rate * payment_type) * factor + future
    };
    let solved = solve_newton(engine, SolverFunction::Rate, 1, guess, |rate| {
        let value = balance(rate);
        let step = 1e-7;
        (value, (balance(rate + step) - value) / step)
    });
    match solved {
        // The balance of payments at the start of their periods vanishes toward -1 for any loan, so
        // the search can close in on -1 instead of a rate.
        Value::Number(rate) if rate < LOWEST_SOLVER_RATE => Value::Error(ErrorKind::Num),
        solved => solved,
    }
}

/// (1 + rate)^periods − 1, without the digits that rounding 1 + rate loses at a small rate.
fn growth(rate: f64, periods: f64) -> f64 {
    (periods * rate.ln_1p()).exp_m1()
}

fn sln(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    depreciation(engine, context, args, false)
}

fn syd(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    depreciation(engine, context, args, true)
}

fn depreciation(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    sum_of_years: bool,
) -> Value {
    let expected = if sum_of_years { 4 } else { 3 };
    if args.len() != expected {
        return Value::Error(ErrorKind::Value);
    }
    let values = match scalar_arguments(engine, context, args, expected) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let (cost, salvage, life) = (values[0], values[1], values[2]);
    let result = if sum_of_years {
        let period = values[3];
        if life <= 0.0 || period <= 0.0 || period > life {
            return Value::Error(ErrorKind::Num);
        }
        (cost - salvage) * (life - period + 1.0) * 2.0 / (life * (life + 1.0))
    } else {
        if life == 0.0 {
            return Value::Error(ErrorKind::Div0);
        }
        (cost - salvage) / life
    };
    financial_value(result)
}

fn db(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 4 || args.len() > 5 {
        return Value::Error(ErrorKind::Value);
    }
    let values = match scalar_arguments(engine, context, args, 5) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let (cost, salvage, life, period) = (values[0], values[1], values[2], values[3]);
    let months = if args.len() == 5 {
        values[4].trunc()
    } else {
        12.0
    };
    if cost < 0.0
        || salvage < 0.0
        || life <= 0.0
        || period <= 0.0
        || !(1.0..=12.0).contains(&months)
    {
        return Value::Error(ErrorKind::Num);
    }
    // A first year shorter than 12 months leaves the rest of it for a year after the life.
    let (life_years, year) = (life.trunc(), period.trunc());
    let last_year = if months < 12.0 {
        life_years + 1.0
    } else {
        life_years
    };
    if year > last_year {
        return Value::Error(ErrorKind::Num);
    }
    if cost == 0.0 {
        return Value::Number(0.0);
    }
    let rate = ((1.0 - (salvage / cost).powf(1.0 / life)) * 1000.0).round() / 1000.0;
    let (life_years, year) = (life_years as u64, year as u64);
    if let Err(kind) = engine.ensure_function_iterations(year) {
        return Value::Error(kind);
    }
    let mut depreciation = cost * rate * months / 12.0;
    let mut book = cost - depreciation;
    for _ in 2..=year.min(life_years) {
        depreciation = book * rate;
        book -= depreciation;
    }
    if year > life_years {
        depreciation = book * rate * (12.0 - months) / 12.0;
    }
    financial_value(depreciation)
}

fn ddb(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    let [_, _, _, _, _] = args else {
        return Value::Error(ErrorKind::Value);
    };
    let values = match scalar_arguments(engine, context, args, 5) {
        Ok(values) => values,
        Err(kind) => return Value::Error(kind),
    };
    let (cost, salvage, life, period, factor) =
        (values[0], values[1], values[2], values[3], values[4]);
    if cost < 0.0 || salvage < 0.0 || life <= 0.0 || period <= 0.0 || period > life || factor <= 0.0
    {
        return Value::Error(ErrorKind::Num);
    }
    if salvage >= cost {
        return Value::Number(0.0);
    }
    if life < 1.0 {
        return financial_value(cost - salvage);
    }
    let period = period.max(1.0);
    if factor >= life {
        return financial_value(if period == 1.0 { cost - salvage } else { 0.0 });
    }
    let rate = factor / life;
    // Closed-form remaining balance avoids work proportional to a caller's life/period.
    // log1p also preserves a small declining rate when 1-rate would round to one.
    let book = cost * ((period - 1.0) * (-rate).ln_1p()).exp();
    financial_value((book * rate).min(book - salvage).max(0.0))
}

/// The payment of a loan, which is not a number at a rate of -1 or below, as in Excel.
fn payment(rate: f64, periods: f64, present: f64, future: f64, payment_type: f64) -> f64 {
    if rate <= -1.0 {
        f64::NAN
    } else if rate == 0.0 {
        -(present + future) / periods
    } else {
        let growth = growth(rate, periods);
        -(future + present * (1.0 + growth)) * rate / ((1.0 + rate * payment_type) * growth)
    }
}

pub(super) fn scalar_arguments(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
    target_len: usize,
) -> Result<Vec<f64>, ErrorKind> {
    let mut values = Vec::with_capacity(target_len);
    for arg in args {
        values.push(required_number(engine, context, arg)?);
    }
    values.resize(target_len, 0.0);
    Ok(values)
}

fn numeric_cashflows(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    args: &[Expr],
) -> Result<Vec<f64>, ErrorKind> {
    let mut values = Vec::new();
    let items = collect_argument_values_with_policy(
        engine,
        context,
        args,
        SheetSpanPolicy::CollectAcrossSheets,
    )?;
    for item in items {
        match item.value {
            Value::Number(number) => values.push(number),
            Value::Error(kind) => return Err(kind),
            Value::Blank | Value::Text(_) | Value::Logical(_) => {}
        }
    }
    Ok(values)
}

/// Iterative function whose documented Excel convergence policy is being applied.
#[derive(Debug, Clone, Copy)]
enum SolverFunction {
    Irr,
    Xirr,
    Rate,
}

/// One solver's maximum iteration count and step tolerance.
#[derive(Debug, Clone, Copy)]
struct SolverPolicy {
    max_iterations: u64,
    tolerance: f64,
}

/// Microsoft documents a function-specific budget: `IRR` and `RATE` try 20 times, while `XIRR`
/// tries 100 times. Their published percentage tolerances also differ by one decimal place.
const EXCEL_IRR_POLICY: SolverPolicy = SolverPolicy {
    max_iterations: 20,
    tolerance: 1e-7,
};
/// `RATE` tries more often than its documentation says: from its default guess, Windows Excel
/// 16.0.20326 finds the rate of 1,000 payments, which takes this search about 100 steps, and gives
/// `#NUM!` for the searches that take it 149 or more.
const EXCEL_RATE_POLICY: SolverPolicy = SolverPolicy {
    max_iterations: 128,
    tolerance: 1e-7,
};
const EXCEL_XIRR_POLICY: SolverPolicy = SolverPolicy {
    max_iterations: 100,
    tolerance: 1e-8,
};
/// Where a guess at or below the pole at -1 starts instead.
const LOWEST_SOLVER_RATE: f64 = -0.999_999;
/// Enough for long loans whose `RATE` search outlasts Excel's budget, such as
/// `RATE(360,-6,1000,0,0,0.5)`.
const EXTENDED_SOLVER_ITERATIONS: u64 = 1_000;
const EXTENDED_SOLVER_TOLERANCE: f64 = 1e-10;

fn solve_newton(
    engine: &Engine<'_>,
    solver_function: SolverFunction,
    work_per_iteration: usize,
    mut guess: f64,
    function: impl Fn(f64) -> (f64, f64),
) -> Value {
    let policy = match engine.financial_solver_semantics() {
        FinancialSolverSemantics::ExcelIterationBudget => match solver_function {
            SolverFunction::Irr => EXCEL_IRR_POLICY,
            SolverFunction::Rate => EXCEL_RATE_POLICY,
            SolverFunction::Xirr => EXCEL_XIRR_POLICY,
        },
        FinancialSolverSemantics::ExtendedSearch => SolverPolicy {
            max_iterations: EXTENDED_SOLVER_ITERATIONS,
            tolerance: EXTENDED_SOLVER_TOLERANCE,
        },
    };
    let Ok(work_per_iteration) = u64::try_from(work_per_iteration.max(1)) else {
        return Value::Error(ErrorKind::Num);
    };
    for iteration in 1_u64..=policy.max_iterations {
        let Some(work) = work_per_iteration.checked_mul(iteration) else {
            return Value::Error(ErrorKind::Num);
        };
        if let Err(kind) = engine.ensure_function_iterations(work) {
            return Value::Error(kind);
        }
        if guess <= -1.0 {
            guess = LOWEST_SOLVER_RATE;
        }
        let (value, derivative) = function(guess);
        if !value.is_finite() || !derivative.is_finite() || derivative.abs() < 1e-14 {
            return Value::Error(ErrorKind::Num);
        }
        let next = guess - value / derivative;
        if next <= -1.0 {
            // A step past the -1 pole moves halfway toward it instead, so the search can recover
            // from an overshoot without pinning at a fixed point where each step barely moves.
            guess = f64::midpoint(guess, -1.0);
            continue;
        }
        if (next - guess).abs() <= policy.tolerance {
            return financial_value(next);
        }
        guess = next;
    }
    Value::Error(ErrorKind::Num)
}

pub(super) fn financial_value(value: f64) -> Value {
    if value.is_finite() {
        Value::Number(value)
    } else {
        Value::Error(ErrorKind::Num)
    }
}

#[cfg(test)]
mod tests {
    use super::{interest_payment, payment};
    use crate::calculation::value::Value;

    fn number(value: Value) -> f64 {
        let Value::Number(number) = value else {
            panic!("number: {value:?}");
        };
        number
    }

    #[test]
    fn a_payment_at_the_start_of_a_period_pays_the_interest_of_the_period_before() {
        // A loan of 8,000 at 10% repaid in three payments at the start of each year.
        let interest =
            |period: f64| number(interest_payment(&[0.1, period, 3.0, 8_000.0, 0.0, 1.0]));
        assert_eq!(interest(1.0), 0.0);
        assert!((interest(2.0) - -507.552_870_090_634_3).abs() < 1e-9);
        assert!((interest(3.0) - -265.861_027_190_332_3).abs() < 1e-9);
        let total = interest(1.0) + interest(2.0) + interest(3.0);
        assert!((total - -773.413_897_280_966_8).abs() < 1e-9, "{total}");
    }

    #[test]
    fn the_interest_of_every_period_adds_up_to_the_payments_less_the_principal() {
        // The payments repay the present value and reach the future value; what they pay beyond
        // that is interest. Paid at the start of each period, they leave the last period's
        // interest, `fv × rate / (1 + rate)`, to the future value.
        for payment_type in [0.0, 1.0] {
            for rate in [0.001, 0.01, 0.05, 0.1, 0.35] {
                for periods in [1.0, 2.0, 3.0, 12.0, 60.0] {
                    for (present, future) in [(8_000.0, 0.0), (-2_500.0, 1_000.0), (0.0, 5_000.0)] {
                        let each = payment(rate, periods, present, future, payment_type);
                        let total = (1..=periods as u32)
                            .map(|period| {
                                number(interest_payment(&[
                                    rate,
                                    f64::from(period),
                                    periods,
                                    present,
                                    future,
                                    payment_type,
                                ]))
                            })
                            .sum::<f64>();
                        let unpaid = if payment_type == 1.0 {
                            future * rate / (1.0 + rate)
                        } else {
                            0.0
                        };
                        let expected = each * periods + present + future - unpaid;
                        assert!(
                            (total - expected).abs() <= 1e-9 * expected.abs().max(1.0),
                            "type {payment_type}, rate {rate}, {periods} periods, pv {present}, \
                             fv {future}: {total} against {expected}"
                        );
                    }
                }
            }
        }
    }
}
