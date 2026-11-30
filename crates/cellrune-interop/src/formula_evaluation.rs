//! Formula evaluation: calculating one formula at a cell without writing it.

use cellrune::{FormulaEvaluation, FormulaEvaluationError, WorkbookSnapshot};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::convert::{cell_reference, range_text, result_to_dto, value_to_dto};
use crate::{CalculationResultDto, CellValueDto, INTEROP_SCHEMA_VERSION, InteropError};

/// A formula to calculate as if entered in one cell, without writing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormulaEvaluationRequestDto {
    /// Case-insensitive sheet name.
    pub sheet: String,
    /// Unqualified A1 address of the cell the formula is calculated in.
    pub address: String,
    /// User formula text with a leading `=`.
    pub formula: String,
}

/// One formula's result at a cell, calculated without writing it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormulaEvaluationDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Semantic revision the formula was calculated against, which the evaluation leaves as is.
    pub semantic_revision: u64,
    /// The cell's result: a value, the top-left value of an array, or why it is unavailable.
    pub result: CalculationResultDto,
    /// The array a result of more than one cell spills from the cell, when it spills.
    pub spill: Option<FormulaSpillDto>,
}

/// The array a formula result spills over.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormulaSpillDto {
    /// The A1 range the array spills over, the evaluated cell at its top left.
    pub range: String,
    /// Values row by row.
    pub rows: Vec<Vec<CellValueDto>>,
}

pub(crate) fn formula_evaluation_dto(
    workbook: &WorkbookSnapshot,
    evaluation: &FormulaEvaluation,
) -> FormulaEvaluationDto {
    FormulaEvaluationDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        semantic_revision: workbook.semantic_revision(),
        result: result_to_dto(evaluation.result(), &|cell| cell_reference(workbook, cell)),
        spill: evaluation.spill().map(|(range, values)| FormulaSpillDto {
            range: range_text(range.start(), range.end()),
            rows: values
                .chunks(range.width() as usize)
                .map(|row| row.iter().map(value_to_dto).collect())
                .collect(),
        }),
    }
}

impl From<FormulaEvaluationError> for InteropError {
    fn from(error: FormulaEvaluationError) -> Self {
        match error {
            FormulaEvaluationError::Validation(error) => error.into(),
            FormulaEvaluationError::Calculation(error) => error.into(),
        }
    }
}
