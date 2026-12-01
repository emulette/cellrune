//! Sheet authoring operations of edit schema v2: range clears, merges, hidden rows and columns,
//! outlines, hyperlinks, notes, and tab colors, and their conversions.

use cellrune::{
    CellAddress, ClearedContent, Column, Comment, Hyperlink, Outline, Row, SheetId, WorkbookChange,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::format_convert::{color_dto, color_from_dto};
use crate::service::parse_range;
use crate::{ColorDto, InteropError};

/// What `clear_range` takes out of its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClearedContentDto {
    /// Values and formulas; each cleared cell's style and number format stay.
    Contents,
    /// Formats: the default style replaces each cell's own.
    Formats,
    /// Both.
    All,
}

/// Sheet authoring operations added to edit schema v2. `clear_range`, `merge_cells`, and
/// `set_rows_hidden` change what formulas read and advance the semantic revision; the others
/// change presentation only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SheetChangeV2Dto {
    /// Clears the contents, the formats, or both of every cell in a range, as Excel's Clear
    /// commands do.
    ClearRange {
        /// Case-insensitive sheet name.
        sheet: String,
        /// A1 range.
        range: String,
        /// What the clear takes out.
        content: ClearedContentDto,
    },
    /// Merges a range, keeping only its top-left value. Fails over another merged range, a table,
    /// an array formula, or a spill range.
    MergeCells {
        /// Case-insensitive sheet name.
        sheet: String,
        /// A1 range.
        range: String,
    },
    /// Unmerges every merged range overlapping a range.
    UnmergeCells {
        /// Case-insensitive sheet name.
        sheet: String,
        /// A1 range.
        range: String,
    },
    /// Hides or shows an inclusive row span. SUBTOTAL and AGGREGATE skip hidden rows.
    SetRowsHidden {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First one-based row.
        first: u32,
        /// Last one-based row.
        last: u32,
        /// Whether the rows are hidden.
        hidden: bool,
    },
    /// Hides or shows an inclusive column span.
    SetColumnsHidden {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First one-based column.
        first: u32,
        /// Last one-based column.
        last: u32,
        /// Whether the columns are hidden.
        hidden: bool,
    },
    /// Sets the outline group level and collapsed flag of an inclusive row span.
    SetRowOutline {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First one-based row.
        first: u32,
        /// Last one-based row.
        last: u32,
        /// Group level from 0 (no group) through 7.
        level: u8,
        /// Whether the groups these rows summarize are collapsed; omitted is `false`.
        #[serde(default)]
        collapsed: bool,
    },
    /// Sets the outline group level and collapsed flag of an inclusive column span.
    SetColumnOutline {
        /// Case-insensitive sheet name.
        sheet: String,
        /// First one-based column.
        first: u32,
        /// Last one-based column.
        last: u32,
        /// Group level from 0 (no group) through 7.
        level: u8,
        /// Whether the groups these columns summarize are collapsed; omitted is `false`.
        #[serde(default)]
        collapsed: bool,
    },
    /// Sets a hyperlink over a range, replacing the hyperlinks it overlaps. A `target` makes an
    /// external link; without one, `location` names a place in this workbook.
    SetHyperlink {
        /// Case-insensitive sheet name.
        sheet: String,
        /// A1 range.
        range: String,
        /// External target, such as a URL, a `mailto:` address, or a file path.
        #[serde(default)]
        target: Option<String>,
        /// A cell reference or defined name, or a place inside the external target.
        #[serde(default)]
        location: Option<String>,
        /// Display text recorded with the link; the cell value is a separate edit.
        #[serde(default)]
        display: Option<String>,
        /// Screen tip.
        #[serde(default)]
        tooltip: Option<String>,
    },
    /// Removes every hyperlink overlapping a range.
    ClearHyperlinks {
        /// Case-insensitive sheet name.
        sheet: String,
        /// A1 range.
        range: String,
    },
    /// Sets a note (legacy comment) on a cell, replacing the note there. Fails on a cell holding a
    /// threaded comment.
    SetComment {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Unqualified A1 address.
        address: String,
        /// Plain text.
        text: String,
        /// Author name; omitted writes none.
        #[serde(default)]
        author: Option<String>,
    },
    /// Removes the note on a cell. Fails on a cell holding a threaded comment.
    ClearComment {
        /// Case-insensitive sheet name.
        sheet: String,
        /// Unqualified A1 address.
        address: String,
    },
    /// Sets or clears the sheet's tab color.
    SetTabColor {
        /// Case-insensitive sheet name.
        sheet: String,
        /// The color; `null` removes it.
        color: Option<ColorDto>,
    },
}

impl SheetChangeV2Dto {
    /// Returns the sheet the operation targets.
    pub(crate) fn sheet(&self) -> &str {
        match self {
            Self::ClearRange { sheet, .. }
            | Self::MergeCells { sheet, .. }
            | Self::UnmergeCells { sheet, .. }
            | Self::SetRowsHidden { sheet, .. }
            | Self::SetColumnsHidden { sheet, .. }
            | Self::SetRowOutline { sheet, .. }
            | Self::SetColumnOutline { sheet, .. }
            | Self::SetHyperlink { sheet, .. }
            | Self::ClearHyperlinks { sheet, .. }
            | Self::SetComment { sheet, .. }
            | Self::ClearComment { sheet, .. }
            | Self::SetTabColor { sheet, .. } => sheet,
        }
    }
}

/// Converts one sheet authoring operation on a resolved sheet.
pub(crate) fn sheet_change(
    sheet_id: SheetId,
    change: SheetChangeV2Dto,
) -> Result<WorkbookChange, InteropError> {
    Ok(match change {
        SheetChangeV2Dto::ClearRange { range, content, .. } => WorkbookChange::clear_range(
            sheet_id,
            parse_range(&range)?,
            match content {
                ClearedContentDto::Contents => ClearedContent::Contents,
                ClearedContentDto::Formats => ClearedContent::Formats,
                ClearedContentDto::All => ClearedContent::All,
            },
        ),
        SheetChangeV2Dto::MergeCells { range, .. } => {
            WorkbookChange::merge_cells(sheet_id, parse_range(&range)?)
        }
        SheetChangeV2Dto::UnmergeCells { range, .. } => {
            WorkbookChange::unmerge_cells(sheet_id, parse_range(&range)?)
        }
        SheetChangeV2Dto::SetRowsHidden {
            first,
            last,
            hidden,
            ..
        } => WorkbookChange::set_rows_hidden(sheet_id, Row::new(first)?, Row::new(last)?, hidden),
        SheetChangeV2Dto::SetColumnsHidden {
            first,
            last,
            hidden,
            ..
        } => WorkbookChange::set_columns_hidden(
            sheet_id,
            Column::new(first)?,
            Column::new(last)?,
            hidden,
        ),
        SheetChangeV2Dto::SetRowOutline {
            first,
            last,
            level,
            collapsed,
            ..
        } => WorkbookChange::set_row_outline(
            sheet_id,
            Row::new(first)?,
            Row::new(last)?,
            Outline::new(level, collapsed)?,
        ),
        SheetChangeV2Dto::SetColumnOutline {
            first,
            last,
            level,
            collapsed,
            ..
        } => WorkbookChange::set_column_outline(
            sheet_id,
            Column::new(first)?,
            Column::new(last)?,
            Outline::new(level, collapsed)?,
        ),
        SheetChangeV2Dto::SetHyperlink {
            range,
            target,
            location,
            display,
            tooltip,
            ..
        } => {
            let range = parse_range(&range)?;
            let mut hyperlink = match (target, location) {
                (Some(target), location) => {
                    let hyperlink = Hyperlink::external(range, target)?;
                    match location {
                        Some(location) => hyperlink.with_location(location)?,
                        None => hyperlink,
                    }
                }
                // A link needs a target or a location; an empty location is refused as one.
                (None, location) => Hyperlink::internal(range, location.unwrap_or_default())?,
            };
            if let Some(display) = display {
                hyperlink = hyperlink.with_display(display)?;
            }
            if let Some(tooltip) = tooltip {
                hyperlink = hyperlink.with_tooltip(tooltip)?;
            }
            WorkbookChange::set_hyperlink(sheet_id, hyperlink)
        }
        SheetChangeV2Dto::ClearHyperlinks { range, .. } => {
            WorkbookChange::clear_hyperlinks(sheet_id, parse_range(&range)?)
        }
        SheetChangeV2Dto::SetComment {
            address,
            text,
            author,
            ..
        } => {
            let note = Comment::note(CellAddress::from_a1(&address)?, text)?;
            WorkbookChange::set_comment(
                sheet_id,
                match author {
                    Some(author) => note.with_author(author)?,
                    None => note,
                },
            )
        }
        SheetChangeV2Dto::ClearComment { address, .. } => {
            WorkbookChange::clear_comment(sheet_id, CellAddress::from_a1(&address)?)
        }
        SheetChangeV2Dto::SetTabColor { color, .. } => {
            WorkbookChange::set_tab_color(sheet_id, color.map(color_from_dto).transpose()?)
        }
    })
}

/// Spells a sheet authoring change of an inverse on the sheet named `sheet`, or `None` for a
/// change that is no sheet authoring change.
pub(crate) fn sheet_change_dto(change: &WorkbookChange, sheet: String) -> Option<SheetChangeV2Dto> {
    let range = |range: &cellrune::CellRange| {
        if range.start() == range.end() {
            range.start().to_string()
        } else {
            format!("{}:{}", range.start(), range.end())
        }
    };
    Some(match change {
        WorkbookChange::ClearRange {
            range: cleared,
            content,
            ..
        } => SheetChangeV2Dto::ClearRange {
            sheet,
            range: range(cleared),
            content: if content.clears_contents() && content.clears_formats() {
                ClearedContentDto::All
            } else if content.clears_contents() {
                ClearedContentDto::Contents
            } else {
                ClearedContentDto::Formats
            },
        },
        WorkbookChange::MergeCells { range: merged, .. } => SheetChangeV2Dto::MergeCells {
            sheet,
            range: range(merged),
        },
        WorkbookChange::UnmergeCells { range: merged, .. } => SheetChangeV2Dto::UnmergeCells {
            sheet,
            range: range(merged),
        },
        WorkbookChange::SetRowsHidden {
            first,
            last,
            hidden,
            ..
        } => SheetChangeV2Dto::SetRowsHidden {
            sheet,
            first: first.get(),
            last: last.get(),
            hidden: *hidden,
        },
        WorkbookChange::SetColumnsHidden {
            first,
            last,
            hidden,
            ..
        } => SheetChangeV2Dto::SetColumnsHidden {
            sheet,
            first: first.get(),
            last: last.get(),
            hidden: *hidden,
        },
        WorkbookChange::SetRowOutline {
            first,
            last,
            outline,
            ..
        } => SheetChangeV2Dto::SetRowOutline {
            sheet,
            first: first.get(),
            last: last.get(),
            level: outline.level(),
            collapsed: outline.collapsed(),
        },
        WorkbookChange::SetColumnOutline {
            first,
            last,
            outline,
            ..
        } => SheetChangeV2Dto::SetColumnOutline {
            sheet,
            first: first.get(),
            last: last.get(),
            level: outline.level(),
            collapsed: outline.collapsed(),
        },
        WorkbookChange::SetHyperlink { hyperlink, .. } => SheetChangeV2Dto::SetHyperlink {
            sheet,
            range: range(&hyperlink.range()),
            target: hyperlink.target().map(str::to_owned),
            location: hyperlink.location().map(str::to_owned),
            display: hyperlink.display().map(str::to_owned),
            tooltip: hyperlink.tooltip().map(str::to_owned),
        },
        WorkbookChange::ClearHyperlinks { range: cleared, .. } => {
            SheetChangeV2Dto::ClearHyperlinks {
                sheet,
                range: range(cleared),
            }
        }
        WorkbookChange::SetComment { comment, .. } => SheetChangeV2Dto::SetComment {
            sheet,
            address: comment.address().to_string(),
            text: comment.text().to_owned(),
            author: comment.author().map(str::to_owned),
        },
        WorkbookChange::ClearComment { address, .. } => SheetChangeV2Dto::ClearComment {
            sheet,
            address: address.to_string(),
        },
        WorkbookChange::SetTabColor { color, .. } => SheetChangeV2Dto::SetTabColor {
            sheet,
            color: color.map(color_dto),
        },
        _ => return None,
    })
}
