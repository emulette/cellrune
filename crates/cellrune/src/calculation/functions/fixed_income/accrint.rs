/// `ACCRINT` — accrued interest of a security that pays periodic interest.
use super::super::super::ast::Expr;
use super::super::super::eval::{Engine, EvalContext};
use super::super::super::value::{ErrorKind, Value};
use super::super::calendar::Date;
use super::super::util::required_number;
use super::day_count::days_between;
use super::model::{CouponFrequency, DayCountBasis};
use super::schedule::{add_months, estimated_periods, is_end_of_month, period_days};
use super::{
    charge_work, check_cancellation, coerce_basis, coerce_date, coerce_frequency,
    date_from_serial_arg, finite_number, poll_loop_cancellation,
};

pub(super) fn call(engine: &Engine<'_>, context: EvalContext<'_>, args: &[Expr]) -> Value {
    if args.len() < 6 || args.len() > 8 {
        return Value::Error(ErrorKind::Value);
    }
    let issue = match coerce_date(engine, context, &args[0]) {
        Ok(serial) => serial,
        Err(kind) => return Value::Error(kind),
    };
    let first_interest = match coerce_date(engine, context, &args[1]) {
        Ok(serial) => serial,
        Err(kind) => return Value::Error(kind),
    };
    let settlement = match coerce_date(engine, context, &args[2]) {
        Ok(serial) => serial,
        Err(kind) => return Value::Error(kind),
    };
    let rate = match required_number(engine, context, &args[3]) {
        Ok(number) => number,
        Err(kind) => return Value::Error(kind),
    };
    let par = match args.get(4) {
        Some(Expr::Missing) | None => 1000.0,
        Some(expr) => match required_number(engine, context, expr) {
            Ok(number) => number,
            Err(kind) => return Value::Error(kind),
        },
    };
    let frequency = match coerce_frequency(engine, context, &args[5]) {
        Ok(frequency) => frequency,
        Err(kind) => return Value::Error(kind),
    };
    let basis = match coerce_basis(engine, context, args.get(6)) {
        Ok(basis) => basis,
        Err(kind) => return Value::Error(kind),
    };
    let calc_method = match args.get(7) {
        None => true,
        Some(Expr::Missing) => true,
        Some(expr) => match required_number(engine, context.reading_toolpak_arguments(false), expr)
        {
            Ok(number) => number != 0.0,
            Err(kind) => return Value::Error(kind),
        },
    };

    if issue >= settlement {
        return Value::Error(ErrorKind::Num);
    }
    if rate <= 0.0 || par <= 0.0 {
        return Value::Error(ErrorKind::Num);
    }

    let issue_date = match date_from_serial_arg(issue, engine) {
        Ok(date) => date,
        Err(kind) => return Value::Error(kind),
    };
    let first_interest_date = match date_from_serial_arg(first_interest, engine) {
        Ok(date) => date,
        Err(kind) => return Value::Error(kind),
    };
    let settlement_date = match date_from_serial_arg(settlement, engine) {
        Ok(date) => date,
        Err(kind) => return Value::Error(kind),
    };
    let work_start = issue_date.min(first_interest_date);
    let work_end = settlement_date.max(first_interest_date);
    let Some(work) = estimated_periods(work_start, work_end, frequency) else {
        return Value::Error(ErrorKind::Num);
    };
    if let Err(kind) = charge_work(engine, context, work) {
        return Value::Error(kind);
    }

    let mut poll = || check_cancellation(context);
    let fraction = match accrued_fraction(
        issue_date,
        first_interest_date,
        settlement_date,
        frequency,
        basis,
        calc_method,
        &mut poll,
    ) {
        Ok(Some(fraction)) => fraction,
        Ok(None) => return Value::Error(ErrorKind::Num),
        Err(kind) => return Value::Error(kind),
    };

    finite_number(par * rate / frequency.as_f64() * fraction)
}

/// Returns the accrued interest in coupon payments, by the rules measured in Windows Excel
/// 16.0.20326. Excel differs for some first interest dates on the 28th to the 30th whose coupon
/// dates reach the end of February.
///
/// Coupon dates are counted from the first interest date. The part before the first coupon after
/// the issue date is measured against its own coupon period, and the part up to settlement against
/// the one ending on the first interest date. Between them `calc_method` `TRUE` counts the whole
/// periods and `FALSE` none, so interest runs from the coupon date before the first interest date
/// and is negative where settlement comes first.
fn accrued_fraction(
    issue: Date,
    first_interest: Date,
    settlement: Date,
    frequency: CouponFrequency,
    basis: DayCountBasis,
    calc_method: bool,
    poll: &mut impl FnMut() -> Result<(), ErrorKind>,
) -> Result<Option<f64>, ErrorKind> {
    let months = frequency.months();
    let end_of_month = is_end_of_month(first_interest);
    // Each coupon date follows from its neighbor, so one a short month moved stays moved.
    let step = |date: Date, months: i64| add_months(date, months, end_of_month);
    let days = |start: Date, end: Date| days_between(start, end, basis);

    let Some(last_start) = step(first_interest, -months) else {
        return Ok(None);
    };
    let last_days = period_days(last_start, first_interest, basis, frequency);
    if issue >= last_start && (!calc_method || settlement <= first_interest) {
        return Ok(Some(days(issue, settlement) / last_days));
    }

    // The coupon period holding the issue date, and the whole periods from its end to `anchor`.
    let (mut issue_start, mut issue_end) = (last_start, first_interest);
    let mut whole_periods = -1_i64;
    let mut visited = 0_usize;
    while issue_start > issue {
        visited += 1;
        poll_loop_cancellation(visited, poll)?;
        issue_end = issue_start;
        let Some(prior) = step(issue_start, -months) else {
            return Ok(None);
        };
        issue_start = prior;
        whole_periods += 1;
    }
    while issue_end <= issue {
        visited += 1;
        poll_loop_cancellation(visited, poll)?;
        issue_start = issue_end;
        let Some(next) = step(issue_end, months) else {
            return Ok(None);
        };
        issue_end = next;
        whole_periods -= 1;
    }
    if issue_start >= last_start && settlement <= issue_end {
        return Ok(Some(days(issue, settlement) / last_days));
    }
    let issue_days = match basis {
        DayCountBasis::European30360 => days(issue_start, issue_end),
        _ => period_days(issue_start, issue_end, basis, frequency),
    };
    let issue_part = if issue > issue_start {
        days(issue, issue_end) / issue_days
    } else if calc_method {
        1.0
    } else {
        0.0
    };
    if !calc_method {
        return Ok(Some(issue_part + days(last_start, settlement) / last_days));
    }

    let mut anchor = last_start;
    if settlement > first_interest {
        anchor = first_interest;
        whole_periods += 1;
        loop {
            visited += 1;
            poll_loop_cancellation(visited, poll)?;
            let Some(next) = step(anchor, months) else {
                return Ok(None);
            };
            if next >= settlement {
                break;
            }
            anchor = next;
            whole_periods += 1;
        }
    }
    Ok(Some(
        issue_part + whole_periods as f64 + days(anchor, settlement) / last_days,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CalculationCellId, CalculationCellResult, CalculationHints, CellAddress, CellContent,
        CellValue, DateSystem, FormulaCell, FormulaDialect, FormulaMetadata, FormulaText,
        Provenance, ProviderIdentity, SavedResult, Sheet, SheetId, SheetName, SheetVisibility,
        WorkbookSnapshot, WorkbookSource,
    };

    const fn date(year: i32, month: u32, day: u32) -> Date {
        Date { year, month, day }
    }

    #[test]
    fn documented_long_first_quasi_coupon_sum_is_segmented() {
        let fraction = accrued_fraction(
            date(2007, 3, 1),
            date(2008, 8, 31),
            date(2008, 5, 1),
            CouponFrequency::Semiannual,
            DayCountBasis::Us30360,
            true,
            &mut || Ok(()),
        )
        .unwrap()
        .unwrap();
        let interest = 1_000.0 * 0.1 / 2.0 * fraction;
        assert!(
            (interest - 116.944_444_444_444).abs() < 1e-12,
            "actual interest: {interest}"
        );
    }

    #[test]
    fn documented_false_method_excludes_the_issue_quasi_period() {
        let fraction = accrued_fraction(
            date(2007, 3, 1),
            date(2008, 8, 31),
            date(2008, 5, 1),
            CouponFrequency::Semiannual,
            DayCountBasis::Us30360,
            false,
            &mut || Ok(()),
        )
        .unwrap()
        .unwrap();
        let interest = 1_000.0 * 0.1 / 2.0 * fraction;
        assert!((interest - 66.944_444_444_444_5).abs() < 1e-12);
    }

    #[test]
    fn calc_method_false_accrues_from_issue_when_settlement_is_in_the_issue_period() {
        // Excel 16.115.2 gives TRUE's value: 25 here and 12.5 for the 2021 bond.
        for (issue, first_interest, settlement, expected) in [
            (date(2024, 1, 1), date(2024, 7, 1), date(2024, 4, 1), 0.5),
            (date(2021, 6, 1), date(2021, 12, 1), date(2021, 9, 1), 0.5),
            (
                date(2008, 3, 5),
                date(2008, 8, 31),
                date(2008, 5, 1),
                56.0 / 180.0,
            ),
        ] {
            for calc_method in [true, false] {
                let fraction = accrued_fraction(
                    issue,
                    first_interest,
                    settlement,
                    CouponFrequency::Semiannual,
                    DayCountBasis::Us30360,
                    calc_method,
                    &mut || Ok(()),
                )
                .unwrap()
                .unwrap();
                assert!(
                    (fraction - expected).abs() < 1e-15,
                    "{settlement:?}: {fraction}"
                );
            }
        }
    }

    #[test]
    fn explicit_missing_calc_method_matches_absent_formula_evaluation() {
        let mut sheet = Sheet::new(
            SheetId::new(1).unwrap(),
            SheetName::new("FixedIncome").unwrap(),
            SheetVisibility::Visible,
        );
        for (address, formula) in [
            (
                "A1",
                "ACCRINT(DATE(2007,3,1),DATE(2008,8,31),DATE(2008,5,1),0.1,1000,2,0)",
            ),
            (
                "A2",
                "ACCRINT(DATE(2007,3,1),DATE(2008,8,31),DATE(2008,5,1),0.1,1000,2,0,)",
            ),
        ] {
            sheet
                .insert_cell(
                    CellAddress::from_a1(address).unwrap(),
                    CellContent::Formula(FormulaCell::new(
                        FormulaDialect::ExcelA1,
                        FormulaText::from_xlsx(formula).unwrap(),
                        SavedResult::Missing,
                        FormulaMetadata::Normal,
                    )),
                )
                .unwrap();
        }
        let workbook = WorkbookSnapshot::new(
            vec![sheet],
            DateSystem::Excel1900,
            CalculationHints::default(),
            WorkbookSource::default(),
            Provenance::new(
                ProviderIdentity::new("fixed-income-test", "1").unwrap(),
                None,
            ),
        )
        .unwrap();
        let calculation =
            crate::calculation::calculate_workbook(&workbook, crate::CalculationOptions::default());
        let result = |address: &str| {
            calculation.cell(CalculationCellId::new(
                SheetId::new(1).unwrap(),
                CellAddress::from_a1(address).unwrap(),
            ))
        };
        assert_eq!(result("A1"), result("A2"));
        let Some(CalculationCellResult::Value(CellValue::Number(value))) = result("A1") else {
            panic!("expected numeric ACCRINT result");
        };
        assert!((value.get() - 116.944_444_444_444).abs() < 1e-12);
    }
}
