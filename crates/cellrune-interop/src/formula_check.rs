//! Formula checks: parsing one formula against a sheet without writing it.

use cellrune::{FormulaCheck, FormulaReferenceKind};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::INTEROP_SCHEMA_VERSION;
use crate::convert::count_u64;

/// A formula to parse as a cell of `sheet` would store it, without writing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormulaCheckRequestDto {
    /// Case-insensitive name of the sheet unqualified references are read on.
    pub sheet: String,
    /// User formula text with a leading `=`.
    pub formula: String,
}

/// Whether a formula parses and, when it does, what it calls and refers to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormulaCheckDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Whether the formula parses.
    pub parses: bool,
    /// Where and why the formula does not parse.
    pub parse_error: Option<FormulaParseErrorDto>,
    /// Each function the formula calls, once, in the order of its first call.
    pub functions: Vec<FormulaCheckFunctionDto>,
    /// Each distinct reference the formula writes, once, in written order; `LET` and `LAMBDA`
    /// locals are not references.
    pub references: Vec<FormulaCheckReferenceDto>,
}

/// Where and why a formula does not parse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormulaParseErrorDto {
    /// Stable code, such as `formula.parse.unexpected_end`.
    pub code: String,
    /// Short human-readable description.
    pub message: String,
    /// UTF-16 offset in the formula, leading `=` included, where the failing text begins.
    pub start_utf16: u64,
    /// UTF-16 offset in the formula where the failing text ends; equal to the start at the end
    /// of the formula.
    pub end_utf16: u64,
    /// The exceeded calculation limit, such as `max_formula_nesting_depth`, for
    /// `formula.parse.resource_limit_exceeded`.
    pub limit: Option<String>,
}

/// A function a checked formula calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormulaCheckFunctionDto {
    /// Canonical uppercase name without storage prefixes such as `_xlfn.`.
    pub name: String,
    /// Whether CellRune calculates the function.
    pub supported: bool,
}

/// One reference a checked formula writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FormulaCheckReferenceDto {
    /// `area` for a cell, range, column, or row; `name` for a defined name or a name the
    /// workbook does not define; `table` for a structured reference; `external` for another
    /// workbook.
    pub kind: String,
    /// The reference as the formula stores it, sheet qualifier included.
    pub text: String,
    /// The sheet it reads: its qualifier, or for an unqualified area the checked sheet.
    pub sheet: Option<String>,
    /// The last sheet of a 3-D reference.
    pub end_sheet: Option<String>,
}

pub(crate) fn formula_check_dto(formula: &str, check: &FormulaCheck) -> FormulaCheckDto {
    FormulaCheckDto {
        schema_version: INTEROP_SCHEMA_VERSION,
        parses: check.parses(),
        parse_error: check.parse_error().map(|error| {
            let span = error.span();
            FormulaParseErrorDto {
                code: error.code().as_str().to_owned(),
                message: error.code().message().to_owned(),
                start_utf16: utf16_offset(formula, span.start),
                end_utf16: utf16_offset(formula, span.end),
                limit: error.limit().map(|limit| limit.as_str().to_owned()),
            }
        }),
        functions: check
            .functions()
            .iter()
            .map(|function| FormulaCheckFunctionDto {
                name: function.name().to_owned(),
                supported: function.supported(),
            })
            .collect(),
        references: check
            .references()
            .iter()
            .map(|reference| FormulaCheckReferenceDto {
                kind: match reference.kind() {
                    FormulaReferenceKind::Area => "area",
                    FormulaReferenceKind::Name => "name",
                    FormulaReferenceKind::Table => "table",
                    _ => "external",
                }
                .to_owned(),
                text: reference.text().to_owned(),
                sheet: reference.sheet().map(str::to_owned),
                end_sheet: reference.end_sheet().map(str::to_owned),
            })
            .collect(),
    }
}

/// Counts the UTF-16 code units before byte `offset` of `text`, a token boundary the parser
/// reported.
fn utf16_offset(text: &str, offset: usize) -> u64 {
    count_u64(text[..offset].encode_utf16().count())
}
