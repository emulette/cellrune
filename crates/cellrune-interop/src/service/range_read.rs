//! Range pages in their optional forms: without empty cells, values only, compact, or within a
//! byte limit.

use cellrune::{
    CalculationCellId, CalculationCellResult, CalculationSnapshot, CellAddress, CellContent,
    CellRange, CellValue, LocaleProfile, NumberFormat, SavedResult, Sheet, WorkbookSnapshot,
};

use super::WorkbookSession;
use super::query::normalized_limit;
use super::values::range_value;
use crate::convert::cell_dto;
use crate::{
    CellDto, CellValueDto, INTEROP_SCHEMA_VERSION, InteropError, RangeCellValueDto, RangePageDto,
    RangeReadOptionsDto, RangeRequestDto, RangeValueDto,
};

/// One position of the page window with what each form needs of it.
struct Position {
    address: CellAddress,
    empty: bool,
    cell: Option<CellDto>,
    value: Option<RangeValueDto>,
    display: Option<String>,
}

impl WorkbookSession {
    /// Reads a bounded row-major page in the form `options` selects. Default options return
    /// exactly what [`Self::read_range`] returns.
    ///
    /// Offset and limit count positions of the range whatever the form, so an omitted empty cell
    /// still advances `next_offset`. With `max_bytes`, the page is the longest prefix of its window
    /// whose serialized JSON fits.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::read_range`], or `interop.page.byte_limit_exceeded` when the
    /// byte limit leaves no room for the page's first position.
    pub fn read_range_with_options(
        &self,
        request: &RangeRequestDto,
        options: &RangeReadOptionsDto,
    ) -> Result<RangePageDto, InteropError> {
        if *options == RangeReadOptionsDto::default() {
            return self.read_range(request);
        }
        let workbook = self.engine.workbook();
        let sheet = workbook
            .sheet_by_name(&request.sheet)
            .ok_or_else(InteropError::sheet_not_found)?;
        let start = CellAddress::from_a1(&request.start)?;
        let end = CellAddress::from_a1(&request.end)?;
        let range = CellRange::new(start, end)?;
        let width = u64::from(range.width());
        let total_cells = u64::from(range.height()) * width;
        if request.offset > total_cells {
            return Err(InteropError::page_offset());
        }
        let limit = normalized_limit(request.limit)?;
        let window = (total_cells - request.offset).min(u64::from(limit));
        let calculation = self.current_calculation();
        let values = options.values_only || options.compact;
        let mut positions = Vec::with_capacity(window as usize);
        for index in request.offset..request.offset + window {
            let address = CellAddress::from_indices(
                start.row().get() + (index / width) as u32,
                start.column().get() + (index % width) as u32,
            )?;
            let value = range_value(workbook, sheet, calculation, address);
            let empty = value.is_none();
            let display = if options.display_text && !empty {
                display_text(workbook, sheet, calculation, address)
            } else {
                None
            };
            positions.push(Position {
                address,
                empty,
                cell: (!(values || (options.omit_empty && empty))).then(|| CellDto {
                    display_text: display.clone(),
                    ..cell_dto(workbook, calculation, sheet.id(), address)
                }),
                value: values.then(|| value.unwrap_or(RangeValueDto::Value(CellValueDto::Blank))),
                display,
            });
        }
        let page = |count: usize| {
            let consumed = request.offset + count as u64;
            let window = &positions[..count];
            let mut page = RangePageDto {
                schema_version: INTEROP_SCHEMA_VERSION,
                sheet: sheet.name().as_str().to_owned(),
                start: start.to_string(),
                end: end.to_string(),
                total_cells,
                offset: request.offset,
                next_offset: (consumed < total_cells).then_some(consumed),
                cells: Vec::new(),
                values: None,
                rows: None,
                display_rows: None,
            };
            if options.compact {
                page.rows = Some(compact_rows(window, options.omit_empty, |position| {
                    position.value.clone()
                }));
                if options.display_text {
                    page.display_rows =
                        Some(compact_rows(window, options.omit_empty, |position| {
                            Some(position.display.clone())
                        }));
                }
            } else if options.values_only {
                page.values = Some(
                    window
                        .iter()
                        .filter(|position| !(options.omit_empty && position.empty))
                        .filter_map(|position| {
                            position.value.clone().map(|value| RangeCellValueDto {
                                address: position.address.to_string(),
                                value,
                                display_text: position.display.clone(),
                            })
                        })
                        .collect(),
                );
            } else {
                page.cells = window
                    .iter()
                    .filter_map(|position| position.cell.clone())
                    .collect();
            }
            page
        };
        let Some(max_bytes) = options.max_bytes else {
            return Ok(page(positions.len()));
        };
        let fits = |count: usize| -> Result<bool, InteropError> {
            let bytes =
                serde_json::to_vec(&page(count)).map_err(|_| InteropError::serialization())?;
            Ok(u64::try_from(bytes.len()).unwrap_or(u64::MAX) <= max_bytes)
        };
        if fits(positions.len())? {
            return Ok(page(positions.len()));
        }
        // Short of the whole window `next_offset` is always a number, so the size grows with the
        // prefix and the longest fitting prefix can be found by bisection.
        if !fits(0)? {
            return Err(InteropError::page_byte_limit());
        }
        let (mut low, mut high) = (0, positions.len() - 1);
        while low < high {
            let middle = (low + high).div_ceil(2);
            if fits(middle)? {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        if low == 0 {
            return Err(InteropError::page_byte_limit());
        }
        Ok(page(low))
    }
}

/// Returns the text the cell at `address` shows: the value the page reports for it rendered with
/// its number format by `cellrune::format_display_text`, in the workbook's date system and the
/// locale of `calculation`. `None` for an unavailable result and for a format whose display is not
/// established, including a built-in format other than General without a known code.
fn display_text(
    workbook: &WorkbookSnapshot,
    sheet: &Sheet,
    calculation: Option<&CalculationSnapshot>,
    address: CellAddress,
) -> Option<String> {
    let calculated = calculation.and_then(|calculation| {
        calculation.materialized_cell(CalculationCellId::new(sheet.id(), address))
    });
    let value = match calculated.map(|cell| cell.result()) {
        Some(CalculationCellResult::Value(value)) => value.clone(),
        Some(CalculationCellResult::Unavailable(_)) => return None,
        None => match sheet.cell(address).map(|cell| cell.content()) {
            Some(CellContent::Literal(value)) => value.clone(),
            Some(CellContent::Formula(formula)) => match formula.saved_result() {
                SavedResult::Present(value) => value.clone(),
                _ => CellValue::Blank,
            },
            None => CellValue::Blank,
        },
    };
    let format = sheet
        .cell(address)
        .map_or_else(NumberFormat::default, |cell| cell.number_format().clone());
    let code = match format.code() {
        Some(code) => code,
        None if format.id() == 0 => "General",
        None => return None,
    };
    let profile = calculation.map_or_else(LocaleProfile::default, |calculation| {
        calculation.options().locale_profile()
    });
    cellrune::format_display_text(&value, code, workbook.date_system(), profile).ok()
}

/// Groups what `item` takes of each position by worksheet row; with `omit_empty`, each row drops
/// its trailing empty cells.
fn compact_rows<T>(
    positions: &[Position],
    omit_empty: bool,
    item: impl Fn(&Position) -> Option<T>,
) -> Vec<Vec<T>> {
    let mut rows: Vec<(u32, Vec<&Position>)> = Vec::new();
    for position in positions {
        let row = position.address.row().get();
        match rows.last_mut() {
            Some((current, members)) if *current == row => members.push(position),
            _ => rows.push((row, vec![position])),
        }
    }
    rows.into_iter()
        .map(|(_, mut members)| {
            if omit_empty {
                while members.last().is_some_and(|position| position.empty) {
                    members.pop();
                }
            }
            members.into_iter().filter_map(&item).collect()
        })
        .collect()
}
