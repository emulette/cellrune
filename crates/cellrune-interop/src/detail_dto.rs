//! Summaries and item pages for a transport whose responses are bounded.
//!
//! In-process callers read the complete receipts and deltas; the MCP server sends these instead.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{CalculationDeltaCellDto, CalculationDeltaDto, CellReferenceDto};

/// One installed calculation without its cells, whose size does not depend on the workbook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationDeltaSummaryDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Monotonic installed-delta cursor.
    pub cursor: u64,
    /// Prior installed result revision.
    pub base_revision: u64,
    /// Workbook revision calculated by this delta.
    pub result_revision: u64,
    /// `incremental` or `full`.
    pub mode: String,
    /// Stable mode-selection reason.
    pub reason: String,
    /// Formula count invalidated before calculation.
    pub dirty_count: u64,
    /// Formula count whose evaluator ran.
    pub evaluated_count: u64,
    /// Formula count parsed while preparing this pass.
    pub parsed_formula_count: u64,
    /// Number of cells whose result or materialization origin changed.
    pub changed_cell_count: u64,
    /// Number of cells removed from the materialization view.
    pub removed_materialized_cell_count: u64,
}

impl From<&CalculationDeltaDto> for CalculationDeltaSummaryDto {
    fn from(delta: &CalculationDeltaDto) -> Self {
        Self {
            schema_version: delta.schema_version,
            cursor: delta.cursor,
            base_revision: delta.base_revision,
            result_revision: delta.result_revision,
            mode: delta.mode.clone(),
            reason: delta.reason.clone(),
            dirty_count: delta.dirty_count,
            evaluated_count: delta.evaluated_count,
            parsed_formula_count: delta.parsed_formula_count,
            changed_cell_count: delta.changed_cells.len() as u64,
            removed_materialized_cell_count: delta.removed_materialized_cells.len() as u64,
        }
    }
}

/// One page of the cells of the first installed calculation after a cursor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CalculationDeltaCellPageDto {
    /// Interop schema version.
    pub schema_version: u32,
    /// Exclusive cursor supplied by the caller.
    pub requested_cursor: u64,
    /// The calculation the page's cells belong to, or `None` when none follows the cursor.
    pub delta: Option<CalculationDeltaSummaryDto>,
    /// Offset of the first returned cell among the changed cells followed by the removed ones.
    pub offset: u64,
    /// Returned cells whose result or materialization origin changed.
    pub changed_cells: Vec<CalculationDeltaCellDto>,
    /// Returned cells removed from the materialization view.
    pub removed_materialized_cells: Vec<CellReferenceDto>,
    /// Cursor for the next page, or `None` when caught up.
    pub next_cursor: Option<u64>,
    /// Offset for the next page, given with `next_cursor`.
    pub next_offset: Option<u64>,
}
