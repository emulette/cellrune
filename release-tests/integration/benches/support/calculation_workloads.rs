use std::hint::black_box;
use std::time::{Duration, Instant};

use cellrune::{
    CalculationCellId, CalculationCellResult, CalculationOptions, CancellationToken, CellAddress,
    CellValue, EditBatch, FormulaText, RecalculationMode, SheetId, WorkbookCalculationSession,
    WorkbookChange, WorkbookDraft, calculate_workbook,
};

/// Full calculations of one formula per data row, each reading the same column of `rows` keys.
pub(super) fn run(rows: u32, iterations: u32, workload: &str) {
    if workload == "model" {
        run_model(rows, iterations);
        return;
    }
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

/// The formulas of each row of the model workload, after a key, a value, and a label: lookups by
/// key, a rounded value, a running total, the value as text, and the label joined to it.
const MODEL_FORMULAS: [&str; 8] = [
    "VLOOKUP(A{row},$A$1:$C${rows},2,FALSE)",
    "INDEX($C$1:$C${rows},MATCH(A{row},$A$1:$A${rows},0))",
    "MATCH(A{row},$A$1:$A${rows},0)",
    "ROUND(B{row}*1.075,2)",
    "{previous}+B{row}",
    "TEXT(B{row},\"#,##0.00\")",
    "C{row}&\" \"&I{row}",
    "IF(G{row}>B{row},\"up\",\"down\")",
];

/// A model workbook of `rows` rows, each holding a key, a value, a label, and the eight
/// [`MODEL_FORMULAS`], calculated in full by a calculation and by a new session, whose results it
/// digests so builds can be compared.
fn run_model(rows: u32, iterations: u32) {
    let mut draft = WorkbookDraft::new();
    let sheet = SheetId::new(1).expect("default sheet");
    // One edit per cell would copy the growing sheet each time; a batch per thousand rows does not.
    let mut changes = Vec::new();
    for row in 1..=rows {
        let key = shuffled(row, rows);
        for (column, value) in [
            (1, CellValue::number(f64::from(key)).expect("finite key")),
            (
                2,
                CellValue::number(f64::from(key % 977) * 1.5).expect("finite value"),
            ),
            (3, CellValue::Text(format!("item {key}"))),
        ] {
            changes.push(WorkbookChange::set_cell_value(
                sheet,
                address(row, column),
                value,
            ));
        }
        for (column, template) in (4..).zip(MODEL_FORMULAS) {
            let previous = if row == 1 {
                "0".to_owned()
            } else {
                format!("H{}", row - 1)
            };
            let formula = template
                .replace("{rows}", &rows.to_string())
                .replace("{previous}", &previous)
                .replace("{row}", &row.to_string());
            changes.push(WorkbookChange::set_cell_formula(
                sheet,
                address(row, column),
                FormulaText::from_xlsx(formula).expect("model formula"),
            ));
        }
        if row % 1_000 == 0 || row == rows {
            draft
                .apply_changes(EditBatch::new(std::mem::take(&mut changes)))
                .expect("model rows");
        }
    }
    let mut calculate_total = Duration::ZERO;
    let mut session_total = Duration::ZERO;
    let mut digest = 0_u64;
    for _ in 0..iterations {
        let started = Instant::now();
        let calculation = calculate_workbook(
            black_box(draft.workbook()),
            black_box(CalculationOptions::default()),
        );
        calculate_total += started.elapsed();
        digest = model_digest(rows, |id| calculation.cell(id).cloned());
        drop(calculation);

        let mut session = WorkbookCalculationSession::new(draft.clone());
        let started = Instant::now();
        session
            .recalculate(
                RecalculationMode::Full,
                CalculationOptions::default(),
                CancellationToken::new(),
            )
            .expect("model session calculation");
        session_total += started.elapsed();
        let calculated = session.calculation().expect("model session calculation");
        let session_digest = model_digest(rows, |id| calculated.cell(id).cloned());
        assert_eq!(
            session_digest, digest,
            "session and calculation results differ"
        );
    }
    println!("cellrune_calculation_workload_v1");
    println!("workload\tmodel");
    println!("rows\t{rows}");
    println!(
        "formulas\t{}",
        u64::from(rows) * MODEL_FORMULAS.len() as u64
    );
    println!("iterations\t{iterations}");
    println!(
        "calculate_mean_ms\t{:.3}",
        calculate_total.as_secs_f64() * 1_000.0 / f64::from(iterations)
    );
    println!(
        "session_full_mean_ms\t{:.3}",
        session_total.as_secs_f64() * 1_000.0 / f64::from(iterations)
    );
    println!("result_digest\t{digest:016x}");
}

/// An FNV-1a digest of every model formula result, which every formula must have as a value.
fn model_digest(
    rows: u32,
    result: impl Fn(CalculationCellId) -> Option<CalculationCellResult>,
) -> u64 {
    let sheet = SheetId::new(1).expect("default sheet");
    let mut digest = 0xcbf2_9ce4_8422_2325_u64;
    for row in 1..=rows {
        for column in 4..4 + MODEL_FORMULAS.len() as u32 {
            let value = match result(CalculationCellId::new(sheet, address(row, column))) {
                Some(CalculationCellResult::Value(value)) => value,
                other => panic!("row {row}, column {column}: {other:?}"),
            };
            for byte in format!("{value:?}").bytes() {
                digest = (digest ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    digest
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
