use std::hint::black_box;
use std::time::{Duration, Instant};

use cellrune::{
    CalculationCellId, CalculationCellResult, CalculationOptions, CellAddress, CellValue,
    FormulaText, SheetId, WorkbookDraft, calculate_workbook,
};

/// Full calculations of one formula per data row, each reading the same column of `rows` keys.
pub(super) fn run(rows: u32, iterations: u32, workload: &str) {
    let formula = formula_for(workload, rows);
    let mut draft = WorkbookDraft::new();
    let sheet = SheetId::new(1).expect("default sheet");
    let conditional = CONDITIONAL_WORKLOADS.contains(&workload);
    for row in 1..=rows {
        draft
            .set_cell_value(sheet, address(row, 1), key(workload, shuffled(row, rows)))
            .expect("key cell");
        if workload == "sum-running-wide" {
            for column in WIDE_COLUMNS {
                draft
                    .set_cell_value(
                        sheet,
                        address(row, column),
                        CellValue::number(f64::from(column)).expect("finite value"),
                    )
                    .expect("wide cell");
            }
        }
        if conditional {
            draft
                .set_cell_value(
                    sheet,
                    address(row, 3),
                    CellValue::number(f64::from(row)).expect("finite value"),
                )
                .expect("value cell");
        }
        draft
            .set_cell_formula(
                sheet,
                address(row, 2),
                FormulaText::from_xlsx(formula(row)).expect("workload formula"),
            )
            .expect("formula cell");
    }
    let mut total = Duration::ZERO;
    for _ in 0..iterations {
        let started = Instant::now();
        let calculation = calculate_workbook(
            black_box(draft.workbook()),
            black_box(CalculationOptions::default()),
        );
        total += started.elapsed();
        let first = calculation
            .cell(CalculationCellId::new(sheet, address(1, 2)))
            .expect("formula result");
        assert!(
            matches!(first, CalculationCellResult::Value(_)),
            "{workload}: {first:?}"
        );
    }
    println!("cellrune_calculation_workload_v1");
    println!("workload\t{workload}");
    println!("rows\t{rows}");
    println!("iterations\t{iterations}");
    println!(
        "calculate_mean_ms\t{:.3}",
        total.as_secs_f64() * 1_000.0 / f64::from(iterations)
    );
}

fn formula_for(workload: &str, rows: u32) -> impl Fn(u32) -> String {
    let range = format!("$A$1:$A${rows}");
    let template = match workload {
        "match" => "MATCH(A{row},{range},0)",
        "xmatch" => "XMATCH(A{row},{range})",
        "xmatch-approximate" => "XMATCH(A{row}+0.5,{range},-1)",
        "xlookup" => "XLOOKUP(A{row},{range},{range})",
        "xlookup-approximate" => "XLOOKUP(A{row}+0.5,{range},{range},,-1)",
        "xlookup-wildcard" => "XLOOKUP(A{row},{range},{range},,2)",
        "lookup" => "LOOKUP(A{row}+0.5,{range})",
        "sumifs" => "SUMIFS({values},{range},A{row})",
        "averageifs" => "AVERAGEIFS({values},{range},A{row})",
        "countif" => "COUNTIF({range},A{row})",
        "countif-at-least" => "COUNTIF({range},\">=\"&A{row})",
        "sum-running" => "SUM($A$1:A{row})",
        "sum-running-wide" => "SUM($A$1:A{row})",
        "average-running" => "AVERAGE($A$1:A{row})",
        "count-running" => "COUNT($A$1:A{row})",
        _ => panic!("unknown workload {workload}"),
    }
    .replace("{range}", &range)
    .replace("{values}", &format!("$C$1:$C${rows}"));
    move |row| template.replace("{row}", &row.to_string())
}

/// The columns beside the keys that the wide workload fills, so a walk down the key column steps
/// over 22 stored cells in each row.
const WIDE_COLUMNS: std::ops::RangeInclusive<u32> = 4..=25;

/// Workloads whose keys repeat over [`KEY_COUNT`] values, with a value column beside them.
const CONDITIONAL_WORKLOADS: [&str; 3] = ["sumifs", "averageifs", "countif"];
const KEY_COUNT: u32 = 1_000;

fn key(workload: &str, value: u32) -> CellValue {
    if CONDITIONAL_WORKLOADS.contains(&workload) {
        CellValue::number(f64::from(value % KEY_COUNT)).expect("finite key")
    } else if workload == "xlookup-wildcard" {
        CellValue::Text(format!("key{value}"))
    } else {
        CellValue::number(f64::from(value)).expect("finite key")
    }
}

/// A fixed permutation of `1..=rows`, so keys are unsorted but repeatable.
fn shuffled(row: u32, rows: u32) -> u32 {
    let start = (u64::from(rows) * 618 / 1_000) as u32;
    let step = (1..=start.max(1))
        .rev()
        .find(|step| gcd(*step, rows) == 1)
        .unwrap_or(1);
    (u64::from(row) * u64::from(step) % u64::from(rows)) as u32 + 1
}

fn gcd(left: u32, right: u32) -> u32 {
    if right == 0 {
        left
    } else {
        gcd(right, left % right)
    }
}

fn address(row: u32, column: u32) -> CellAddress {
    CellAddress::from_indices(row, column).expect("workload address")
}
