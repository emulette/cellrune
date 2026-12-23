//! Median time of each step of a previewed edit, from every state its base workbook can be in:
//! preparing it, running it, paging its report through the interop layer, and installing it.
//!
//! `cargo bench -p cellrune-integration-tests --bench transaction [-- <formulas> [samples]]`

use std::hint::black_box;
use std::time::{Duration, Instant};

use cellrune::{
    CalculationDecisionReason, CalculationExecutionMode, CalculationOptions, CancellationToken,
    RecalculationMode, WorkbookTransactionReport,
};
use cellrune_interop::{CalculationOptionsDto, RecalculationModeDto, TransactionDetailSectionDto};

#[path = "support/transaction_workload.rs"]
mod workload;

use workload::Scenario;

const DEFAULT_FORMULAS: u32 = 10_000;
const DEFAULT_SAMPLES: usize = 10;
const PAGE_ITEMS: u32 = 1_000;
const STEPS: [&str; 5] = [
    "edit_only_prepare_ms",
    "transaction_prepare_ms",
    "run_ms",
    "install_ms",
    "interop_paging_ms",
];

fn main() {
    let numbers = std::env::args()
        .skip(1)
        .filter_map(|argument| argument.parse::<u32>().ok())
        .collect::<Vec<_>>();
    let formulas = numbers.first().copied().unwrap_or(DEFAULT_FORMULAS);
    let samples = numbers
        .get(1)
        .map_or(DEFAULT_SAMPLES, |samples| *samples as usize);
    assert!(formulas >= 2, "the workload has two input cells");
    assert!(samples > 0, "at least one sample is required");

    println!("formulas\t{formulas}");
    println!("samples\t{samples}");
    for scenario in Scenario::ALL {
        black_box(measure(scenario, formulas));
        let measured = (0..samples)
            .map(|_| measure(scenario, formulas))
            .collect::<Vec<_>>();
        for (index, step) in STEPS.into_iter().enumerate() {
            let mut times = measured
                .iter()
                .map(|sample| sample[index])
                .collect::<Vec<_>>();
            times.sort_unstable();
            println!(
                "{}.{step}\t{:.3}",
                scenario.as_str(),
                times[times.len() / 2].as_secs_f64() * 1_000.0
            );
        }
    }
}

/// The time of each of [`STEPS`] in order.
fn measure(scenario: Scenario, formulas: u32) -> [Duration; 5] {
    let mut session = workload::core_session(formulas, scenario);
    let revision = session.workbook().semantic_revision();
    let batch = workload::core_transaction_batch(scenario);

    let started = Instant::now();
    let edit_only = session
        .prepare_changes(revision, batch.clone())
        .expect("edit-only prepare");
    let edit_only_prepare = started.elapsed();
    drop(edit_only);

    let started = Instant::now();
    let prepared = session
        .prepare_transaction(
            revision,
            batch,
            RecalculationMode::Auto,
            CalculationOptions::default(),
            CancellationToken::new(),
        )
        .expect("transaction prepare");
    let transaction_prepare = started.elapsed();

    let started = Instant::now();
    let mut completed = prepared.run().expect("transaction run");
    let run = started.elapsed();
    assert_scenario(scenario, completed.report());

    let started = Instant::now();
    black_box(
        session
            .install_transaction(&mut completed)
            .expect("transaction install"),
    );
    let install = started.elapsed();
    [
        edit_only_prepare,
        transaction_prepare,
        run,
        install,
        measure_interop_paging(scenario, formulas),
    ]
}

fn measure_interop_paging(scenario: Scenario, formulas: u32) -> Duration {
    let mut session = workload::interop_session(formulas, scenario);
    let preview = session
        .preview_changes(
            session.summary().semantic_revision,
            workload::interop_transaction_batch(scenario),
            RecalculationModeDto::Auto,
            CalculationOptionsDto::default(),
        )
        .expect("interop preview");
    let started = Instant::now();
    black_box(serde_json::to_vec(&preview).expect("serialize preview summary"));
    for section in [
        TransactionDetailSectionDto::Affected,
        TransactionDetailSectionDto::Evaluated,
        TransactionDetailSectionDto::PreviewResults,
        TransactionDetailSectionDto::PreviewIssues,
        TransactionDetailSectionDto::InstallResults,
    ] {
        let mut cursor = None;
        loop {
            let page = session
                .preview_changes_page(preview.preview_id, section, cursor, PAGE_ITEMS)
                .expect("interop preview page");
            black_box(serde_json::to_vec(&page).expect("serialize preview page"));
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
    }
    started.elapsed()
}

/// Requires the run to have taken the path its scenario is named for.
fn assert_scenario(scenario: Scenario, report: &WorkbookTransactionReport) {
    let base_decision = match scenario {
        Scenario::MissingBaseCalculation => CalculationDecisionReason::InitialCalculation,
        Scenario::StalePendingUncalculatedEdit => CalculationDecisionReason::DirtySubset,
        Scenario::OptionsMismatchedBase => CalculationDecisionReason::OptionsChanged,
        Scenario::CurrentCalculatedBase | Scenario::TopologyFullFallback => {
            CalculationDecisionReason::NoDirtyFormulas
        }
    };
    assert_eq!(report.base_decision_reason(), base_decision);
    let candidate_mode = if scenario == Scenario::TopologyFullFallback {
        CalculationExecutionMode::Full
    } else {
        CalculationExecutionMode::Incremental
    };
    assert_eq!(report.candidate_execution_mode(), candidate_mode);
}
