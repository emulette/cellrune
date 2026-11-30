//! CSV import and export DTOs.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Options for opening CSV as a one-sheet workbook.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CsvReadOptionsDto {
    /// Name of the sheet the input is read into; omitted selects `Sheet1`.
    #[serde(default)]
    pub sheet_name: Option<String>,
    /// Field delimiter: `,`, `;`, a tab, `|`, or a space; omitted selects `,`.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Most cells holding a value the input may give; omitted selects the read limit on the
    /// cells of one worksheet.
    #[serde(default)]
    pub max_cells: Option<u64>,
}

/// One sheet to export as CSV.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CsvWriteRequestDto {
    /// Case-insensitive sheet name.
    pub sheet: String,
    /// Field delimiter: `,`, `;`, a tab, `|`, or a space; omitted selects `,`.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Most cells the output may hold, counted over the rectangle from A1 through the last used
    /// row and column; omitted leaves the output unlimited.
    #[serde(default)]
    pub max_cells: Option<u64>,
}
