use super::super::super::criteria::{ExactCriterion, equal_numbers};
use super::super::super::eval::Engine;
use super::super::super::pipeline::calculate_and_compile;
use super::super::lookup_index::LookupIndexCache;
use crate::{
    CalculationCellId, CalculationLimits, CalculationOptions, CellAddress, CellValue, ExcelError,
    FormulaText, SheetId, WorkbookDraft,
};

/// Values in `A1:A40` and three `COUNTIF` calls over `range`, enough to index it.
fn counted_workbook(range: &str) -> WorkbookDraft {
    counted_workbook_with(range, "1")
}

/// Values in `A1:A40` and three `COUNTIF` calls with `criterion` over `range`.
fn counted_workbook_with(range: &str, criterion: &str) -> WorkbookDraft {
    let mut draft = WorkbookDraft::new();
    let sheet = SheetId::new(1).expect("default sheet");
    for row in 1..=40 {
        draft
            .set_cell_value(
                sheet,
                CellAddress::from_indices(row, 1).expect("data address"),
                CellValue::number(f64::from(row % 3)).expect("finite"),
            )
            .expect("data");
    }
    for row in 1..=3 {
        draft
            .set_cell_formula(
                sheet,
                CellAddress::from_indices(row, 26).expect("formula address"),
                FormulaText::from_xlsx(format!("COUNTIF({range},{criterion})")).expect("formula"),
            )
            .expect("formula cell");
    }
    draft
}

fn criteria_cache_cells(engine: &Engine<'_>) -> Vec<usize> {
    let mut cache = engine.lookup_index_cache().borrow_mut();
    LookupIndexCache::criteria_mut(&mut cache)
        .indexes
        .iter()
        .map(|(_, index)| index.texts.words.len())
        .collect()
}

#[test]
fn a_criteria_range_beyond_the_reference_budget_is_never_indexed() {
    // Each call reports max_array_cells after reading the budget, so an index of the range would
    // read all of its cells for nothing.
    let limits = CalculationLimits::default()
        .with_max_array_cells(1_000)
        .expect("nonzero limit");
    let draft = counted_workbook("$A$1:$J$200");
    let engine = Engine::evaluate(
        draft.workbook(),
        CalculationOptions::default().with_limits(limits),
    );
    assert!(criteria_cache_cells(&engine).is_empty());
}

#[test]
fn a_criteria_index_reads_only_the_populated_rows_of_its_range() {
    let draft = counted_workbook("$A$1:$A$100000");
    let engine = Engine::evaluate(draft.workbook(), CalculationOptions::default());
    // One 64-bit word covers the 40 populated cells.
    assert_eq!(criteria_cache_cells(&engine), vec![1]);
}

#[test]
fn an_index_matches_numbers_to_fifteen_digits_only_when_the_criterion_does() {
    let mut draft = WorkbookDraft::new();
    let sheet = SheetId::new(1).expect("default sheet");
    for row in 1..=40 {
        let formula = match row % 3 {
            0 => "0.1+0.2",
            1 => "0.3",
            _ => "0.30000000000001",
        };
        draft
            .set_cell_formula(
                sheet,
                CellAddress::from_indices(row, 1).expect("data address"),
                FormulaText::from_xlsx(formula).expect("formula"),
            )
            .expect("data");
    }
    for row in 1..=3 {
        draft
            .set_cell_formula(
                sheet,
                CellAddress::from_indices(row, 26).expect("formula address"),
                FormulaText::from_xlsx("COUNTIF($A$1:$A$40,0.3)").expect("formula"),
            )
            .expect("formula cell");
    }
    let engine = Engine::evaluate(draft.workbook(), CalculationOptions::default());
    let mut cache = engine.lookup_index_cache().borrow_mut();
    let indexes = &LookupIndexCache::criteria_mut(&mut cache).indexes;
    let [(_, index)] = indexes.as_slice() else {
        panic!("one criteria index, got {}", indexes.len());
    };
    let offsets = |approximate| {
        index
            .matching(&ExactCriterion::Number {
                number: 0.3,
                equal_numbers: equal_numbers(0.3, approximate),
            })
            .0
    };
    let rows = |remainders: &[u32]| {
        (1..=40_u32)
            .filter(|row| remainders.contains(&(row % 3)))
            .map(|row| row - 1)
            .collect::<Vec<_>>()
    };
    assert_eq!(offsets(true), rows(&[0, 1]));
    assert_eq!(offsets(false), rows(&[1]));
}

const SUMMED_ROWS: u32 = 60;
/// Copies of each conditional formula calculated together, enough for later copies to use the
/// criteria index and the group sums of earlier ones.
const SUMMED_COPIES: usize = 4;

/// Keys in column A and values in column B, which hold numbers, text, blanks, a logical, and in
/// the rows keyed `err` an error; the formulas fill column D.
fn summed_workbook(formulas: &[String]) -> WorkbookDraft {
    let mut draft = WorkbookDraft::new();
    let sheet = SheetId::new(1).expect("default sheet");
    let keys = ["a", "b", "c", "err"];
    for row in 1..=SUMMED_ROWS {
        let key = keys[(row % 4) as usize];
        draft
            .set_cell_value(
                sheet,
                summed_address(row, 1),
                CellValue::Text(key.to_owned()),
            )
            .expect("key");
        let value = match (key, row % 5) {
            ("err", 0) => CellValue::Error(ExcelError::NotAvailable),
            (_, 1) => CellValue::Text("x".to_owned()),
            (_, 2) => CellValue::Blank,
            (_, 3) => CellValue::Logical(true),
            _ => CellValue::number(f64::from(row) / 10.0).expect("finite"),
        };
        if !matches!(value, CellValue::Blank) {
            draft
                .set_cell_value(sheet, summed_address(row, 2), value)
                .expect("value");
        }
    }
    for (index, formula) in formulas.iter().enumerate() {
        let row = u32::try_from(index).expect("formula row") + 1;
        draft
            .set_cell_formula(
                sheet,
                summed_address(row, 4),
                FormulaText::from_xlsx(formula).expect("formula"),
            )
            .expect("formula cell");
    }
    draft
}

fn summed_address(row: u32, column: u32) -> CellAddress {
    CellAddress::from_indices(row, column).expect("test address")
}

/// Calculates [`SUMMED_COPIES`] copies of every formula together, where later copies use the
/// criteria index and shared sums, and each formula alone, where it scans, and requires the same
/// results and the same total work, under the default limits and a tight work limit.
fn assert_shared_matches_alone(build: fn(&[String]) -> WorkbookDraft, formulas: &[String]) {
    let shared = formulas
        .iter()
        .cloned()
        .cycle()
        .take(formulas.len() * SUMMED_COPIES)
        .collect::<Vec<_>>();
    let sheet = SheetId::new(1).expect("default sheet");
    for limits in [
        CalculationLimits::default(),
        CalculationLimits::default()
            .with_max_function_iterations(40)
            .expect("iteration limit"),
    ] {
        let options = CalculationOptions::default().with_limits(limits);
        let (shared_snapshot, _, shared_work) =
            calculate_and_compile(build(&shared).workbook(), options, || false)
                .expect("shared calculation");
        let (mut iterations, mut reads) = (0, 0);
        for (index, formula) in formulas.iter().enumerate() {
            let (alone, _, alone_work) = calculate_and_compile(
                build(std::slice::from_ref(formula)).workbook(),
                options,
                || false,
            )
            .expect("lone calculation");
            for copy in 0..SUMMED_COPIES {
                let row = u32::try_from(copy * formulas.len() + index).expect("row") + 1;
                assert_eq!(
                    shared_snapshot.cell(CalculationCellId::new(sheet, summed_address(row, 4))),
                    alone.cell(CalculationCellId::new(sheet, summed_address(1, 4))),
                    "{formula} (copy {copy})"
                );
            }
            iterations += alone_work.function_iterations;
            reads += alone_work.reference_cells;
        }
        let copies = u64::try_from(SUMMED_COPIES).expect("copies");
        assert_eq!(shared_work.function_iterations, iterations * copies);
        assert_eq!(shared_work.reference_cells, reads * copies);
    }
}

#[test]
fn shared_group_sums_return_and_charge_what_each_call_alone_does() {
    let last = SUMMED_ROWS;
    let mut formulas = Vec::new();
    for key in ["\"a\"", "\"b\"", "\"err\"", "\"zzz\""] {
        formulas.push(format!("SUMIFS($B$1:$B${last},$A$1:$A${last},{key})"));
        formulas.push(format!("AVERAGEIFS($B$1:$B${last},$A$1:$A${last},{key})"));
        formulas.push(format!("SUMIF($A$1:$A${last},{key},$B$1:$B${last})"));
        formulas.push(format!("AVERAGEIF($A$1:$A${last},{key},$B$1:$B${last})"));
        formulas.push(format!(
            "SUMIFS($B$1:$B${last},$A$1:$A${last},{key},$A$1:$A${last},{key})"
        ));
    }
    assert_shared_matches_alone(summed_workbook, &formulas);
}

/// Numbers in column A, among them zero, negative zero, `0.1+0.2`, and large magnitudes, with
/// text reading as numbers, blanks, logicals, and errors; the formulas fill column D.
fn ordered_workbook(formulas: &[String]) -> WorkbookDraft {
    let mut draft = WorkbookDraft::new();
    let sheet = SheetId::new(1).expect("default sheet");
    for row in 1..=SUMMED_ROWS {
        let value = match row % 12 {
            0 => CellValue::Blank,
            1 => CellValue::number(-0.0).expect("finite"),
            2 => CellValue::number(0.1 + 0.2).expect("finite"),
            3 => CellValue::Text("5".to_owned()),
            4 => CellValue::Text(" 7".to_owned()),
            5 => CellValue::Logical(true),
            6 => CellValue::Error(ExcelError::Value),
            7 => CellValue::number(1e300).expect("finite"),
            8 => CellValue::number(-f64::from(row)).expect("finite"),
            9 => CellValue::number(0.3).expect("finite"),
            _ => CellValue::number(f64::from(row % 7)).expect("finite"),
        };
        if !matches!(value, CellValue::Blank) {
            draft
                .set_cell_value(sheet, summed_address(row, 1), value)
                .expect("value");
        }
    }
    for (index, formula) in formulas.iter().enumerate() {
        let row = u32::try_from(index).expect("formula row") + 1;
        draft
            .set_cell_formula(
                sheet,
                summed_address(row, 4),
                FormulaText::from_xlsx(formula).expect("formula"),
            )
            .expect("formula cell");
    }
    draft
}

#[test]
fn indexed_number_orderings_count_and_charge_what_each_call_alone_does() {
    let last = SUMMED_ROWS;
    let mut formulas = Vec::new();
    for criterion in [
        "\">=0\"",
        "\"<0\"",
        "\">0.3\"",
        "\"<=0.3\"",
        "\">=5\"",
        "\"<7\"",
        "\">1E299\"",
        "\"<=-30\"",
        "\">=\"&0.1+0.2",
    ] {
        formulas.push(format!("COUNTIF($A$1:$A${last},{criterion})"));
        formulas.push(format!("COUNTIFS($A$1:$A${last},{criterion})"));
        formulas.push(format!("COUNTIF($A:$A,{criterion})"));
    }
    assert_shared_matches_alone(ordered_workbook, &formulas);
}

#[test]
fn repeated_number_orderings_index_their_range() {
    let draft = counted_workbook_with("$A$1:$A$40", "\">=1\"");
    let engine = Engine::evaluate(draft.workbook(), CalculationOptions::default());
    assert_eq!(criteria_cache_cells(&engine), vec![1]);
}

#[test]
fn a_result_written_inside_a_value_range_drops_its_group_sums() {
    let mut cache = super::CriteriaIndexCache::default();
    let range = crate::calculation::runtime::Rect {
        sheet: 0,
        row_start: 1,
        col_start: 2,
        row_end: 40,
        col_end: 2,
        whole_rows: false,
    };
    let area = super::CriteriaArea::new(&range, 40, 1).expect("area");
    let sum = super::GroupSum {
        total: 1.0,
        count: 1,
        has_error: false,
    };
    cache.insert_sum(area, vec![0, 3], sum);
    cache.invalidate_cell((0, 41, 2));
    cache.invalidate_cell((0, 5, 1));
    assert!(
        !cache.is_empty(),
        "cells outside the value range keep its sums"
    );
    cache.invalidate_cell((0, 40, 2));
    assert!(cache.is_empty());
    assert_eq!(cache.summed_offsets, 0);

    cache.insert_sum(area, vec![1], sum);
    cache.invalidate_rect(&crate::calculation::runtime::Rect {
        row_start: 10,
        row_end: 12,
        col_start: 1,
        col_end: 3,
        ..range
    });
    assert!(cache.is_empty());
}
