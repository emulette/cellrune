//! Calculates the committed Excel-saved oracle workbooks and compares the results with their
//! reviewed expectations, or reports the expectations the current calculation produces.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cellrune::{
    CalculationCellId, CalculationCellResult, CalculationOptions, CellContent, Locale,
    LocaleProfile, ReadOptions, SavedResult, WorkbookSnapshot, calculate_workbook, read_xlsx_path,
};
use cellrune_integration_tests::oracle::{
    CaseManifest, Classification, Expectations, Metadata, Observations, ObservedCase,
    ObservedValue, OracleSuite, values_match,
};

#[path = "check_excel_oracle/array.rs"]
mod array;
#[path = "check_excel_oracle/report.rs"]
mod report;
#[path = "check_excel_oracle/selection.rs"]
mod selection;

const USAGE: &str = "usage: check_excel_oracle [--report <oracle-directory> [output.json]]";
const METADATA_FILE: &str = "metadata.json";
const EXPECTATIONS_FILE: &str = "expectations.json";
const SUITE_FILE: &str = "suite.json";
const OBSERVATIONS_FILE: &str = "observations.json";
const MESSAGE_NO_ORACLES: &str = "no oracle metadata files found";
const MESSAGE_PROFILE_LOCALE: &str = "host profile directory has no locale profile";
const MESSAGE_EXPECTATION_KEYS: &str =
    "expectation keys must exactly equal the selected workbook cases";
const MESSAGE_UNCLASSIFIED: &str = "unclassified oracle case";

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let result = match arguments.as_slice() {
        [] => audit_all(&oracle_root()),
        [flag, directory] if flag == "--report" => report::report(Path::new(directory), None),
        [flag, directory, output] if flag == "--report" => {
            report::report(Path::new(directory), Some(Path::new(output)))
        }
        _ => Err(vec![USAGE.to_owned()]),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problems) => {
            for problem in problems {
                eprintln!("error: {problem}");
            }
            ExitCode::FAILURE
        }
    }
}

fn oracle_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance")
}

fn audit_all(root: &Path) -> Result<(), Vec<String>> {
    let mut metadata_files = Vec::new();
    collect_metadata(root, &mut metadata_files)?;
    metadata_files.sort();
    if metadata_files.is_empty() {
        return Err(vec![format!("{}: {MESSAGE_NO_ORACLES}", root.display())]);
    }
    let mut problems = Vec::new();
    for metadata_path in metadata_files {
        let directory = metadata_path
            .parent()
            .expect("metadata path always has a parent");
        match load_oracle(directory, true) {
            Ok(loaded) => {
                let counts = audit_loaded(&loaded, &mut problems);
                println!(
                    "{}: cases={} match={} divergent={} not_implemented={} host_unsupported={} excluded={}",
                    loaded.directory.display(),
                    counts.total,
                    counts.matched,
                    counts.divergent,
                    counts.not_implemented,
                    counts.host_unsupported,
                    counts.excluded,
                );
            }
            Err(error) => problems.push(error),
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

fn collect_metadata(directory: &Path, output: &mut Vec<PathBuf>) -> Result<(), Vec<String>> {
    let entries = fs::read_dir(directory)
        .map_err(|error| vec![format!("{}: {error}", directory.display())])?;
    for entry in entries {
        let path = entry
            .map_err(|error| vec![format!("{}: {error}", directory.display())])?
            .path();
        if path.is_dir() {
            collect_metadata(&path, output)?;
        } else if path.file_name().is_some_and(|name| name == METADATA_FILE) {
            output.push(path);
        }
    }
    Ok(())
}

struct LoadedOracle {
    directory: PathBuf,
    expectations: Expectations,
    workbook: WorkbookSnapshot,
    selected: BTreeMap<String, CalculationCellId>,
    /// Present for a host profile of a suite, keyed by stable case key.
    observations: Option<BTreeMap<String, ObservedCase>>,
    calculation: cellrune::CalculationSnapshot,
}

/// Reads and calculates one oracle directory. A directory whose parent holds a `suite.json` is a
/// host profile: its cases are the suite manifest's active cases, keyed by stable case key, and
/// its observations hold the array results Excel saved. Any other directory selects its cases
/// from the workbook as its metadata declares, keyed by address.
fn load_oracle(directory: &Path, require_expectations: bool) -> Result<LoadedOracle, String> {
    let metadata: Metadata = read_json(&directory.join(METADATA_FILE))?;
    let workbook_path = directory.join(&metadata.workbook);
    let workbook = read_xlsx_path(&workbook_path, ReadOptions::default())
        .map_err(|error| format!("{}: {error}", workbook_path.display()))?;
    let selected_by_address = selection::select_cases(&workbook, &metadata.case_selection)?;
    let suite_path = directory
        .parent()
        .map(|parent| parent.join(SUITE_FILE))
        .filter(|path| path.is_file());
    let (selected, observations, locale_profile) = match suite_path {
        Some(suite_path) => {
            let binding = load_suite_binding(directory, &suite_path, selected_by_address)?;
            (
                binding.selected,
                Some(binding.observations),
                binding.locale_profile,
            )
        }
        None => (selected_by_address, None, LocaleProfile::default()),
    };
    let expectations_path = directory.join(EXPECTATIONS_FILE);
    let expectations = if expectations_path.exists() {
        read_json(&expectations_path)?
    } else if require_expectations {
        return Err(format!("{}: file is required", expectations_path.display()));
    } else {
        Expectations::new()
    };
    let calculation = calculate_workbook(
        &workbook,
        CalculationOptions::default().with_locale_profile(locale_profile),
    );
    Ok(LoadedOracle {
        directory: directory.to_path_buf(),
        expectations,
        workbook,
        selected,
        observations,
        calculation,
    })
}

struct SuiteBinding {
    selected: BTreeMap<String, CalculationCellId>,
    observations: BTreeMap<String, ObservedCase>,
    locale_profile: LocaleProfile,
}

fn load_suite_binding(
    directory: &Path,
    suite_path: &Path,
    mut selected_by_address: BTreeMap<String, CalculationCellId>,
) -> Result<SuiteBinding, String> {
    let directory_name = directory
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| {
            format!(
                "{}: oracle directory name is not UTF-8",
                directory.display()
            )
        })?;
    let suite: OracleSuite = read_json(suite_path)?;
    let suite_directory = suite_path.parent().expect("suite path always has a parent");
    let manifest_path = suite_directory.join(&suite.case_manifest.file);
    let manifest: CaseManifest = read_json(&manifest_path)?;
    let observations: Observations = read_json(&directory.join(OBSERVATIONS_FILE))?;

    let mut selected = BTreeMap::new();
    for oracle_case in manifest
        .cases
        .iter()
        .filter(|oracle_case| oracle_case.active)
    {
        let formula_address = oracle_case.formula_address.as_deref().ok_or_else(|| {
            format!(
                "{}: active case {} has no formula address",
                manifest_path.display(),
                oracle_case.case_key
            )
        })?;
        let id = selected_by_address.remove(formula_address).ok_or_else(|| {
            format!(
                "{}: active manifest address is not a workbook formula: {formula_address}",
                manifest_path.display()
            )
        })?;
        selected.insert(oracle_case.case_key.clone(), id);
    }
    let observations = observations
        .cases
        .into_iter()
        .map(|observation| (observation.case_key.clone(), observation))
        .collect();
    Ok(SuiteBinding {
        selected,
        observations,
        locale_profile: profile_locale(directory_name)?,
    })
}

/// The locale conventions a host profile calculated with, passed explicitly because CellRune never
/// reads the host locale. Both hosts ran an English interface with Korean regional settings. Excel
/// Online labels `GROUPBY` and `PIVOTBY` totals in the regional language, while Mac Excel 2021
/// labels them in its English interface.
fn profile_locale(directory_name: &str) -> Result<LocaleProfile, String> {
    match directory_name {
        "online" => Ok(LocaleProfile::new(Locale::KoKr)),
        "desktop-2021" => Ok(LocaleProfile::new(Locale::KoKr).with_display_language(Locale::EnUs)),
        other => Err(format!("{other}: {MESSAGE_PROFILE_LOCALE}")),
    }
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))
}

#[derive(Default)]
struct Counts {
    total: usize,
    matched: usize,
    divergent: usize,
    not_implemented: usize,
    host_unsupported: usize,
    excluded: usize,
}

fn audit_loaded(loaded: &LoadedOracle, problems: &mut Vec<String>) -> Counts {
    let selected_keys = loaded.selected.keys().collect::<BTreeSet<_>>();
    let expectation_keys = loaded.expectations.keys().collect::<BTreeSet<_>>();
    if selected_keys != expectation_keys {
        let missing = selected_keys.difference(&expectation_keys).take(10);
        let extra = expectation_keys.difference(&selected_keys).take(10);
        problems.push(format!(
            "{}: {MESSAGE_EXPECTATION_KEYS}; missing={:?} extra={:?}",
            loaded.directory.display(),
            missing.collect::<Vec<_>>(),
            extra.collect::<Vec<_>>()
        ));
    }
    let mut counts = Counts {
        total: loaded.expectations.len(),
        ..Counts::default()
    };
    for (key, expectation) in &loaded.expectations {
        let context = format!("{}: {key}", loaded.directory.display());
        let Some(id) = loaded.selected.get(key).copied() else {
            continue;
        };
        let compare_array_calculation = matches!(
            expectation.classification,
            Classification::Match | Classification::Divergent
        );
        let array_audit = loaded
            .observations
            .as_ref()
            .and_then(|observations| observations.get(key))
            .filter(|_| compare_array_calculation)
            .and_then(|observation| {
                array::audit_observed_result(&context, loaded, id, observation, problems)
            });
        let array_mismatch_count = array_audit.as_ref().map(|audit| audit.mismatch_count);
        let result = calculated_result(loaded, id);
        match expectation.classification {
            Classification::Match => {
                let actual = match observed_result(result) {
                    Ok(Some(actual)) => actual,
                    Ok(None) => {
                        problems.push(format!("{context}: expected a value, got unavailable"));
                        continue;
                    }
                    Err(error) => {
                        problems.push(format!("{context}: {error}"));
                        continue;
                    }
                };
                match values_match(
                    &actual,
                    &ObservedValue::from_expectation(expectation),
                    expectation.comparator,
                ) {
                    Ok(true) if calculated_case_matches(true, array_mismatch_count) => {
                        counts.matched += 1;
                    }
                    Ok(true) => problems.push(format!(
                        "{context}: {} array result cells differ from Excel",
                        array_mismatch_count.unwrap_or_default()
                    )),
                    Ok(false) => problems.push(format!(
                        "{context}: expected {:?}, got {actual:?}",
                        ObservedValue::from_expectation(expectation)
                    )),
                    Err(error) => problems.push(format!("{context}: {error}")),
                }
            }
            Classification::Divergent => {
                let mut divergence_is_current = true;
                let actual = match observed_result(result) {
                    Ok(Some(actual)) => actual,
                    Ok(None) => {
                        problems.push(format!("{context}: divergent case did not produce a value"));
                        continue;
                    }
                    Err(error) => {
                        problems.push(format!("{context}: {error}"));
                        continue;
                    }
                };
                let expected = ObservedValue::from_expectation(expectation);
                let scalar_matches = match values_match(&actual, &expected, expectation.comparator)
                {
                    Ok(matches) => matches,
                    Err(error) => {
                        problems.push(format!("{context}: {error}"));
                        continue;
                    }
                };
                if calculated_case_matches(scalar_matches, array_mismatch_count) {
                    problems.push(format!("{context}: divergent case now matches Excel"));
                    divergence_is_current = false;
                }
                let Some(recorded) = ObservedValue::from_recorded_cellrune(expectation) else {
                    problems.push(format!(
                        "{context}: divergent case lacks CellRune value/type"
                    ));
                    continue;
                };
                match values_match(&actual, &recorded, expectation.comparator) {
                    Ok(true) => {}
                    Ok(false) => {
                        problems.push(format!(
                            "{context}: CellRune side changed from {recorded:?} to {actual:?}"
                        ));
                        divergence_is_current = false;
                    }
                    Err(error) => {
                        problems.push(format!("{context}: {error}"));
                        divergence_is_current = false;
                    }
                }
                match (&array_audit, &expectation.cellrune_result) {
                    (Some(audit), Some(recorded)) if audit.signature_mismatch_count > 0 => {
                        if &audit.calculated != recorded {
                            problems.push(format!(
                                "{context}: CellRune array result changed from {recorded:?} to {:?}",
                                audit.calculated
                            ));
                            divergence_is_current = false;
                        }
                    }
                    (Some(audit), None) if audit.signature_mismatch_count > 0 => {
                        problems.push(format!(
                            "{context}: divergent array case lacks a CellRune result signature"
                        ));
                        divergence_is_current = false;
                    }
                    (Some(_), Some(_)) => {
                        problems.push(format!(
                            "{context}: matching array result retains a stale CellRune result signature"
                        ));
                        divergence_is_current = false;
                    }
                    (None, Some(_)) => {
                        problems.push(format!(
                            "{context}: scalar case cannot record a CellRune array result"
                        ));
                        divergence_is_current = false;
                    }
                    (Some(_), None) | (None, None) => {}
                }
                if divergence_is_current {
                    counts.divergent += 1;
                }
            }
            Classification::NotImplemented => {
                if matches!(result, Some(CalculationCellResult::Unavailable(_))) {
                    counts.not_implemented += 1;
                } else {
                    problems.push(format!("{context}: not-implemented case now calculates"));
                }
            }
            Classification::HostUnsupported => {
                counts.host_unsupported += 1;
            }
            Classification::Excluded | Classification::Unreadable => {
                counts.excluded += 1;
            }
            Classification::Unclassified => {
                problems.push(format!("{context}: {MESSAGE_UNCLASSIFIED}"));
            }
        }
    }
    counts
}

fn calculated_case_matches(scalar_matches: bool, array_mismatch_count: Option<usize>) -> bool {
    scalar_matches && array_mismatch_count.unwrap_or_default() == 0
}

/// The result a workbook saved in a cell, as CellRune reads it.
fn source_value(
    workbook: &WorkbookSnapshot,
    id: CalculationCellId,
) -> Result<Option<ObservedValue>, String> {
    let sheet = workbook
        .sheet_by_id(id.sheet_id())
        .ok_or_else(|| format!("unknown sheet id {}", id.sheet_id().get()))?;
    let Some(cell) = sheet.cell(id.address()) else {
        return Ok(None);
    };
    match cell.content() {
        CellContent::Literal(value) => ObservedValue::from_cell(value).map(Some),
        CellContent::Formula(formula) => match formula.saved_result() {
            SavedResult::Present(value) => ObservedValue::from_cell(value).map(Some),
            SavedResult::Missing => Ok(None),
            SavedResult::Invalid(issue) => Err(format!(
                "invalid saved result {} ({:?})",
                issue.code().as_str(),
                issue.raw_value()
            )),
        },
    }
}

fn calculated_result(
    loaded: &LoadedOracle,
    id: CalculationCellId,
) -> Option<&CalculationCellResult> {
    loaded
        .calculation
        .materialized_cell(id)
        .map(cellrune::MaterializedCalculationCell::result)
        .or_else(|| loaded.calculation.cell(id))
}

fn observed_result(
    result: Option<&CalculationCellResult>,
) -> Result<Option<ObservedValue>, String> {
    result.map_or(Ok(None), ObservedValue::from_result)
}

#[cfg(test)]
mod tests {
    use super::{audit_all, oracle_root};

    #[test]
    fn committed_excel_oracles_match_reviewed_expectations() {
        if let Err(problems) = audit_all(&oracle_root()) {
            panic!(
                "committed Excel oracle audit failed:\n{}",
                problems.join("\n")
            );
        }
    }
}
