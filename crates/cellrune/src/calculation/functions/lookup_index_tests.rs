use super::super::super::eval::Engine;
use super::super::super::pipeline::calculate_and_compile;
use crate::{
    CalculationCellId, CalculationLimits, CalculationOptions, CellAddress, CellValue, ExcelError,
    FormulaText, SheetId, WorkbookDraft,
};

const ROWS: u32 = 120;
/// Copies of the lookup formulas calculated together, enough for linear searches to earn every
/// range an index before the last copies search it.
const SHARED_COPIES: usize = 4;

/// Lookup values covering every equality class: present and absent numbers, zero (which equals a
/// blank cell under `compare`), numbers stored as text, mixed-case text, empty text, logicals,
/// text holding wildcard syntax, and a blank reference.
const LOOKUPS: &[&str] = &[
    "7",
    "50.5",
    "-100",
    "\"item60\"",
    "\"zzz\"",
    "0",
    "-3.5",
    "999",
    "5",
    "\"apple\"",
    "\"APPLE\"",
    "\"pear\"",
    "\"\"",
    "TRUE",
    "FALSE",
    "\"a*e\"",
    "\"5\"",
    "Z1",
];

fn data_value(row: u32) -> CellValue {
    match row % 12 {
        0 => CellValue::number(f64::from(row % 9)).expect("finite"),
        1 => CellValue::Text(["Apple", "apple", "PEAR", "Fig"][(row % 4) as usize].to_owned()),
        2 => CellValue::Text(" 5".to_owned()),
        3 => CellValue::Text(String::new()),
        4 => CellValue::Logical(row.is_multiple_of(2)),
        5 => CellValue::Error(ExcelError::NotAvailable),
        6 => CellValue::number(-3.5).expect("finite"),
        7 => CellValue::Text("a*e".to_owned()),
        8 => CellValue::Blank,
        9 => CellValue::number(-0.0).expect("finite"),
        10 => CellValue::Text(format!("item{row}")),
        _ => CellValue::number(f64::from(row)).expect("finite"),
    }
}

/// A column of numbers, blank cells, and errors, which nearest-value searches answer through ranks.
fn number_value(row: u32) -> CellValue {
    match row % 10 {
        0 => CellValue::Blank,
        1 => CellValue::Error(ExcelError::NotAvailable),
        2 => CellValue::number(-0.0).expect("finite"),
        3 => CellValue::number(f64::from(row / 20)).expect("finite"),
        4 => CellValue::number(7.0).expect("finite"),
        5 => CellValue::number(-3.5).expect("finite"),
        6 => CellValue::number(50.5).expect("finite"),
        7 => CellValue::number(f64::from(row)).expect("finite"),
        8 => CellValue::number(-100.0).expect("finite"),
        _ => CellValue::number(f64::from(row % 9)).expect("finite"),
    }
}

/// A column of text, blank cells, and errors.
fn text_value(row: u32) -> CellValue {
    match row % 6 {
        0 => CellValue::Blank,
        1 => CellValue::Text("Apple".to_owned()),
        2 => CellValue::Text("pear".to_owned()),
        3 => CellValue::Text(String::new()),
        4 => CellValue::Error(ExcelError::DivisionByZero),
        _ => CellValue::Text(format!("item{row}")),
    }
}

/// A column of text and errors without blank cells.
fn dense_text_value(row: u32) -> CellValue {
    match row % 5 {
        0 => CellValue::Text("apple".to_owned()),
        1 => CellValue::Text("PEAR".to_owned()),
        2 => CellValue::Text("fig".to_owned()),
        3 => CellValue::Error(ExcelError::Value),
        _ => CellValue::Text(format!("k{row}")),
    }
}

/// A column of typed data and the value each of its rows holds.
type TypedColumn = (u32, fn(u32) -> CellValue);

/// The columns holding [`number_value`], [`text_value`], and [`dense_text_value`].
const TYPED_COLUMNS: [TypedColumn; 3] = [(7, number_value), (8, text_value), (9, dense_text_value)];

fn lookup_formulas() -> Vec<String> {
    let last = ROWS;
    let mut formulas = Vec::new();
    for lookup in LOOKUPS {
        formulas.push(format!("VLOOKUP({lookup},$A$1:$B${last},2,FALSE)"));
        formulas.push(format!("MATCH({lookup},$A$1:$A${last},0)"));
        formulas.push(format!(
            "XLOOKUP({lookup},$A$1:$A${last},$B$1:$B${last},\"none\",0,1)"
        ));
        formulas.push(format!(
            "XLOOKUP({lookup},$A$1:$A${last},$B$1:$B${last},\"none\",0,-1)"
        ));
        formulas.push(format!("HLOOKUP({lookup},Data!$A$1:$DP$2,2,FALSE)"));
        formulas.push(format!("MATCH({lookup},INDIRECT(\"A1:A{last}\"),0)"));
        // Approximate searches over the same unsorted data.
        formulas.push(format!("VLOOKUP({lookup},$A$1:$B${last},2,TRUE)"));
        formulas.push(format!("VLOOKUP({lookup},$A$1:$B${last},2)"));
        formulas.push(format!("HLOOKUP({lookup},Data!$A$1:$DP$2,2,TRUE)"));
        formulas.push(format!("MATCH({lookup},$A$1:$A${last},1)"));
        formulas.push(format!("MATCH({lookup},$A$1:$A${last})"));
        formulas.push(format!("MATCH({lookup},$A$1:$A${last},-1)"));
    }
    formulas.extend(array_and_nearest_formulas());
    formulas
}

/// XMATCH in its match and search modes, inexact XLOOKUP, and LOOKUP, over the mixed column and
/// over each typed column with lookup values of its type and one of another.
fn array_and_nearest_formulas() -> Vec<String> {
    let last = ROWS;
    let numbers = ["7", "0", "-3.5", "999", "\"apple\""];
    let texts = ["\"apple\"", "\"zzz\"", "\"\"", "7"];
    let mixed = [
        "7",
        "0",
        "999",
        "\"apple\"",
        "\"zzz\"",
        "\"\"",
        "TRUE",
        "\"a*e\"",
        "Z1",
    ];
    let mut formulas = Vec::new();
    for (column, lookups) in [
        ("A", &mixed[..]),
        ("G", &numbers),
        ("H", &texts),
        ("I", &texts),
    ] {
        let range = format!("${column}$1:${column}${last}");
        for lookup in lookups {
            for modes in ["", ",-1", ",1", ",2", ",-1,-1", ",1,-1", ",1,2"] {
                formulas.push(format!("XMATCH({lookup},{range}{modes})"));
            }
            for modes in ["-1,1", "1,-1", "2,1", "2,-1"] {
                formulas.push(format!(
                    "XLOOKUP({lookup},{range},$B$1:$B${last},\"none\",{modes})"
                ));
            }
            formulas.push(format!("LOOKUP({lookup},{range},$B$1:$B${last})"));
        }
    }
    for lookup in mixed {
        formulas.push(format!("LOOKUP({lookup},$A$1:$B${last})"));
        formulas.push(format!("LOOKUP({lookup},Data!$A$1:$DP$2)"));
    }
    formulas
}

/// A workbook holding the lookup data and the given formulas in column D of the first sheet.
fn workbook(formulas: &[String]) -> WorkbookDraft {
    let mut draft = WorkbookDraft::new();
    let sheet = SheetId::new(1).expect("default sheet");
    let data = draft
        .add_sheet(crate::SheetName::new("Data").expect("sheet name"))
        .expect("data sheet");
    for row in 1..=ROWS {
        let value = data_value(row);
        if !matches!(value, CellValue::Blank) {
            draft
                .set_cell_value(sheet, address(row, 1), value.clone())
                .expect("vertical data");
            draft
                .set_cell_value(data, address(1, row), value)
                .expect("horizontal data");
        }
        for (column, value) in TYPED_COLUMNS {
            let value = value(row);
            if !matches!(value, CellValue::Blank) {
                draft
                    .set_cell_value(sheet, address(row, column), value)
                    .expect("typed data");
            }
        }
        let result = CellValue::number(f64::from(row) * 10.0).expect("finite");
        draft
            .set_cell_value(sheet, address(row, 2), result.clone())
            .expect("vertical results");
        draft
            .set_cell_value(data, address(2, row), result)
            .expect("horizontal results");
    }
    for (index, formula) in formulas.iter().enumerate() {
        let row = u32::try_from(index).expect("formula row") + 1;
        draft
            .set_cell_formula(
                sheet,
                address(row, 4),
                FormulaText::from_xlsx(formula).expect("lookup formula"),
            )
            .expect("formula cell");
    }
    draft
}

fn address(row: u32, column: u32) -> CellAddress {
    CellAddress::from_indices(row, column).expect("test address")
}

/// The lookup formulas repeated [`SHARED_COPIES`] times.
fn shared_formulas() -> Vec<String> {
    let formulas = lookup_formulas();
    let copies = formulas.len() * SHARED_COPIES;
    formulas.into_iter().cycle().take(copies).collect()
}

/// Calculates copies of every formula together, where repeated searches use an index, and each
/// formula alone, where its only search scans, and requires the same results and the same total
/// work.
fn assert_indexed_matches_linear(options: CalculationOptions) {
    let formulas = lookup_formulas();
    let shared = workbook(&shared_formulas());
    let (shared_snapshot, _, shared_work) =
        calculate_and_compile(shared.workbook(), options, || false).expect("shared calculation");
    let sheet = SheetId::new(1).expect("default sheet");
    let mut function_iterations = 0;
    let mut reference_cells = 0;
    for (index, formula) in formulas.iter().enumerate() {
        let alone = workbook(std::slice::from_ref(formula));
        let (alone_snapshot, _, alone_work) =
            calculate_and_compile(alone.workbook(), options, || false).expect("lone calculation");
        for copy in 0..SHARED_COPIES {
            let row = u32::try_from(copy * formulas.len() + index).expect("formula row") + 1;
            assert_eq!(
                shared_snapshot.cell(CalculationCellId::new(sheet, address(row, 4))),
                alone_snapshot.cell(CalculationCellId::new(sheet, address(1, 4))),
                "{formula} (copy {copy})"
            );
        }
        function_iterations += alone_work.function_iterations;
        reference_cells += alone_work.reference_cells;
    }
    let copies = u64::try_from(SHARED_COPIES).expect("copy count");
    assert_eq!(
        shared_work.function_iterations,
        function_iterations * copies
    );
    assert_eq!(shared_work.reference_cells, reference_cells * copies);
}

#[test]
fn indexed_lookups_return_and_charge_what_linear_searches_do() {
    let shared = workbook(&shared_formulas());
    let engine = Engine::evaluate(shared.workbook(), CalculationOptions::default());
    let cache = engine.lookup_index_cache().borrow();
    for horizontal in [false, true] {
        assert!(
            cache
                .indexes
                .iter()
                .any(|(area, _)| area.horizontal == horizontal),
            "repeated searches must index the {} range",
            if horizontal { "horizontal" } else { "vertical" }
        );
    }
    drop(cache);

    assert_indexed_matches_linear(CalculationOptions::default());
}

#[test]
fn repeated_xmatch_lookup_and_inexact_xlookup_searches_index_their_ranges() {
    let last = ROWS;
    for formula in [
        format!("XMATCH(7,$G$1:$G${last})"),
        format!("XMATCH(7,$G$1:$G${last},-1,2)"),
        format!("LOOKUP(7,$G$1:$G${last},$B$1:$B${last})"),
        format!("LOOKUP(7,$A$1:$B${last})"),
        format!("XLOOKUP(7,$G$1:$G${last},$B$1:$B${last},,-1)"),
        format!("XLOOKUP(\"zzz\",$H$1:$H${last},$B$1:$B${last},,2,-1)"),
    ] {
        let copies = vec![formula.clone(); 2 * SCANNED_LENGTHS];
        let draft = workbook(&copies);
        let engine = Engine::evaluate(draft.workbook(), CalculationOptions::default());
        assert!(
            !engine.lookup_index_cache().borrow().indexes.is_empty(),
            "{formula} must index its range"
        );
    }
}

#[test]
fn computed_lookup_arrays_are_evaluated_once() {
    let last = ROWS;
    let computed = |array: &str| format!("LET(x,SUM($A$1:$A${last}),{array})");
    let sheet = SheetId::new(1).expect("default sheet");
    let calculate = |formula: &str, options: CalculationOptions| {
        let draft = workbook(&[formula.to_owned()]);
        let (snapshot, _, work) =
            calculate_and_compile(draft.workbook(), options, || false).expect("calculation");
        (
            snapshot
                .cell(CalculationCellId::new(sheet, address(1, 4)))
                .cloned(),
            work.reference_cells,
        )
    };
    let (_, argument_cells) = calculate(&computed("{1,2,3}"), CalculationOptions::default());
    // An array cell limit the argument's cells fit once but not twice.
    let limited = CalculationOptions::default().with_limits(
        CalculationLimits::default()
            .with_max_array_cells(u64::from(last) + 30)
            .expect("array cell limit"),
    );
    for (formula, expected) in [
        (format!("XMATCH(2,{})", computed("{1,2,3}")), 2.0),
        (format!("LOOKUP(2,{})", computed("{1,2,3}")), 2.0),
        (format!("LOOKUP(2,{{1,2,3}},{})", computed("{4,5,6}")), 5.0),
    ] {
        let number =
            crate::CalculationCellResult::Value(CellValue::number(expected).expect("finite"));
        assert_eq!(
            calculate(&formula, CalculationOptions::default()),
            (Some(number.clone()), argument_cells),
            "{formula}"
        );
        assert_eq!(calculate(&formula, limited).0, Some(number), "{formula}");
    }
}

/// Searches of a range's whole length after which the range is indexed.
const SCANNED_LENGTHS: usize = super::SCANNED_LENGTHS_BEFORE_INDEXING as usize;

#[test]
fn searches_that_could_exceed_a_limit_scan_and_fail_where_linear_searches_fail() {
    for limits in [
        CalculationLimits::default()
            .with_max_function_iterations(30)
            .expect("iteration limit"),
        CalculationLimits::default()
            .with_max_array_cells(150)
            .expect("array cell limit"),
    ] {
        assert_indexed_matches_linear(CalculationOptions::default().with_limits(limits));
    }
}

#[test]
fn a_result_written_inside_an_indexed_range_drops_the_index() {
    let mut cache = super::LookupIndexCache::default();
    let area = super::LookupArea {
        sheet: 0,
        row: 1,
        column: 1,
        length: 40,
        horizontal: false,
    };
    let index = std::sync::Arc::new(super::ExactLookupIndex {
        values: std::collections::HashMap::new(),
        blanks: None,
        contains_nan: false,
        engine_issue: None,
        texts_before: vec![0; 41],
        nonempty_texts_before: vec![0; 41],
        blanks_before: vec![0; 41],
        approximate: std::sync::OnceLock::new(),
        ranks: std::sync::OnceLock::new(),
    });
    cache.insert(area, std::sync::Arc::clone(&index));
    cache.invalidate_cell((0, 41, 1));
    cache.invalidate_cell((0, 1, 2));
    assert!(cache.get(area).is_some(), "cells outside the range keep it");

    cache.record_linear_reads(area, 40 * super::SCANNED_LENGTHS_BEFORE_INDEXING);
    cache.invalidate_cell((0, 40, 1));
    assert!(cache.get(area).is_none());
    assert!(
        !cache.is_due(area),
        "an invalidated range waits for new linear reads"
    );
}

fn empty_index(length: u32) -> std::sync::Arc<super::ExactLookupIndex> {
    let prefix = vec![0; length as usize + 1];
    std::sync::Arc::new(super::ExactLookupIndex {
        values: std::collections::HashMap::new(),
        blanks: None,
        contains_nan: false,
        engine_issue: None,
        texts_before: prefix.clone(),
        nonempty_texts_before: prefix.clone(),
        blanks_before: prefix,
        approximate: std::sync::OnceLock::new(),
        ranks: std::sync::OnceLock::new(),
    })
}

#[test]
fn an_evicted_range_waits_for_new_linear_reads_before_it_is_indexed_again() {
    // Lookups that search more ranges in turn than the cache holds would otherwise rebuild, on
    // every search, the index the previous build evicted.
    let mut cache = super::LookupIndexCache::default();
    let area = |column| super::LookupArea {
        sheet: 0,
        row: 1,
        column,
        length: 40,
        horizontal: false,
    };
    cache.record_linear_reads(area(1), 40 * super::SCANNED_LENGTHS_BEFORE_INDEXING);
    assert!(cache.is_due(area(1)));
    cache.insert(area(1), empty_index(40));
    for column in 2..=u32::try_from(super::MAX_INDEXES).expect("index count") + 1 {
        cache.insert(area(column), empty_index(40));
    }
    assert!(
        cache.get(area(1)).is_none(),
        "the least recently used index is evicted"
    );
    assert!(!cache.is_due(area(1)));
}

#[test]
fn an_expanding_range_searched_twice_per_row_keeps_scanning() {
    // `$A$1:A{n}` is a different range on every row; an index built for its two searches would
    // cost more than the searches.
    let mut draft = WorkbookDraft::new();
    let sheet = SheetId::new(1).expect("default sheet");
    let rows = 4 * super::MIN_INDEXED_LENGTH;
    for row in 1..=rows {
        draft
            .set_cell_value(
                sheet,
                address(row, 1),
                CellValue::Text(format!("v{}", row % 50)),
            )
            .expect("key");
    }
    for row in super::MIN_INDEXED_LENGTH + 1..=rows {
        let previous = row - 1;
        let formula = format!(
            "IF(ISNUMBER(MATCH(A{row},$A$1:A{previous},0)),MATCH(A{row},$A$1:A{previous},0),0)"
        );
        draft
            .set_cell_formula(
                sheet,
                address(row, 2),
                FormulaText::from_xlsx(&formula).expect("formula"),
            )
            .expect("formula cell");
    }
    let engine = Engine::evaluate(draft.workbook(), CalculationOptions::default());
    assert!(engine.lookup_index_cache().borrow().indexes.is_empty());
}

#[test]
fn scans_of_computed_arrays_poll_cancellation_as_they_go() {
    // Each formula searches a computed array, which reads no cell, once per lookup value. Every
    // value is past the array's last, so each search scans all of it.
    const LOOKUPS: u32 = 256;
    const ARRAY_LENGTH: u32 = 4_096;
    const SCANNED_VALUES_BETWEEN_POLLS: u32 = 256;
    let scan_polls = LOOKUPS * (ARRAY_LENGTH / SCANNED_VALUES_BETWEEN_POLLS);
    let options = CalculationOptions::default().with_limits(
        CalculationLimits::default()
            .with_max_function_iterations(u64::MAX)
            .expect("positive function iteration limit"),
    );
    let count_polls = |formula: String, stop: u32| {
        let draft = workbook(&[formula]);
        let polls = std::cell::Cell::new(0_u32);
        let result = calculate_and_compile(draft.workbook(), options, || {
            polls.set(polls.get() + 1);
            polls.get() >= stop
        });
        (result.is_ok(), polls.get())
    };
    // Building the two arrays polls too.
    let (_, building_polls) = count_polls(
        "SUM(IFERROR(SEQUENCE(256)+4096,0),SEQUENCE(4096))".to_owned(),
        u32::MAX,
    );
    for call in [
        "MATCH(SEQUENCE(256)+4096,SEQUENCE(4096),0)",
        "MATCH(SEQUENCE(256)+4096,SEQUENCE(4096),1)",
        "LOOKUP(SEQUENCE(256)+4096,SEQUENCE(4096))",
        "VLOOKUP(SEQUENCE(256)+4096,SEQUENCE(4096),1,FALSE)",
        "VLOOKUP(SEQUENCE(256)+4096,SEQUENCE(4096),1,TRUE)",
        "HLOOKUP(SEQUENCE(1,256)+4096,SEQUENCE(1,4096),1,FALSE)",
        "HLOOKUP(SEQUENCE(1,256)+4096,SEQUENCE(1,4096),1,TRUE)",
        "XMATCH(SEQUENCE(256)+4096,SEQUENCE(4096))",
        "XMATCH(SEQUENCE(256)+4096,SEQUENCE(4096),-1)",
    ] {
        let formula = format!("SUM(IFERROR({call},0))");
        let (completed, polls) = count_polls(formula.clone(), u32::MAX);
        assert!(completed, "{call}");
        assert!(
            polls >= building_polls + scan_polls / 2,
            "{call} polled {polls} times, {building_polls} of them while building its arrays"
        );

        let stop = polls - scan_polls / 4;
        let (completed, polled) = count_polls(formula, stop);
        assert!(!completed, "{call} ignored its cancellation");
        assert!(
            polled < stop + 100,
            "{call} went on for {} polls after its cancellation",
            polled - stop
        );
    }
}
