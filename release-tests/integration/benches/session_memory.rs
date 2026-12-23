//! Live heap that a calculated session keeps, and the peak that one edit and its recalculation
//! add to it, over formulas that do not depend on each other.
//!
//! `cargo bench -p cellrune-integration-tests --bench session_memory [-- <formulas>]`

use std::hint::black_box;

use cellrune::{
    CalculationOptions, CancellationToken, CellAddress, CellValue, EditBatch, FiniteNumber,
    FormulaText, RecalculationMode, SheetId, WorkbookCalculationSession, WorkbookChange,
};
use system_alloc_stats::SystemWithStats;

#[global_allocator]
static ALLOCATOR: SystemWithStats = SystemWithStats;

const DEFAULT_FORMULAS: u32 = 10_000;

fn main() {
    let formulas = std::env::args()
        .skip(1)
        .find_map(|argument| argument.parse().ok())
        .unwrap_or(DEFAULT_FORMULAS);

    let before = ALLOCATOR.use_curr();
    let mut session = independent_session(formulas);
    let edited = ALLOCATOR.use_curr();
    recalculate(&mut session, RecalculationMode::Full);
    let calculated = ALLOCATOR.use_curr();

    ALLOCATOR.reset();
    let base = ALLOCATOR.use_curr();
    session
        .apply_changes(
            session.workbook().semantic_revision(),
            EditBatch::new([WorkbookChange::set_cell_value(
                sheet(),
                address(1, 1),
                number(2.0),
            )]),
        )
        .expect("one-cell edit");
    recalculate(&mut session, RecalculationMode::Auto);
    let stats = ALLOCATOR.stats();
    black_box(&session);

    println!("formulas\t{formulas}");
    println!("workbook_bytes\t{}", edited.saturating_sub(before));
    println!("calculation_bytes\t{}", calculated.saturating_sub(edited));
    println!(
        "one_edit_peak_bytes\t{}",
        stats.use_max.saturating_sub(base)
    );
    println!(
        "one_edit_retained_bytes\t{}",
        stats.use_curr.saturating_sub(base)
    );
}

fn independent_session(formulas: u32) -> WorkbookCalculationSession {
    let mut changes = Vec::with_capacity(formulas as usize * 2);
    for row in 1..=formulas {
        changes.push(WorkbookChange::set_cell_value(
            sheet(),
            address(row, 1),
            number(1.0),
        ));
        changes.push(WorkbookChange::set_cell_formula(
            sheet(),
            address(row, 2),
            FormulaText::from_xlsx(format!("A{row}+1")).expect("generated formula"),
        ));
    }
    let mut session = WorkbookCalculationSession::create();
    session
        .apply_changes(0, EditBatch::new(changes))
        .expect("independent workload");
    session
}

fn recalculate(session: &mut WorkbookCalculationSession, mode: RecalculationMode) {
    session
        .recalculate(
            mode,
            CalculationOptions::default(),
            CancellationToken::new(),
        )
        .expect("benchmark calculation");
}

fn sheet() -> SheetId {
    SheetId::new(1).expect("default sheet")
}

fn address(row: u32, column: u32) -> CellAddress {
    CellAddress::from_indices(row, column).expect("benchmark address")
}

fn number(value: f64) -> CellValue {
    CellValue::Number(FiniteNumber::new(value).expect("finite benchmark number"))
}
