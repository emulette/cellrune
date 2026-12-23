//! Reads the cells a workbook stores of a workbook it links to.

use std::collections::BTreeMap;
use std::sync::Arc;

use quick_xml::events::Event;

use super::super::package::PartPath;
use super::super::xml::{
    XmlAttributes, XmlBudget, decode_cdata, decode_reference, decode_text, is_spreadsheet_element,
    read_attributes, read_event, reader, require_spreadsheet_element,
};
use super::super::xstring::decode_xstring;
use super::super::{ReadLimits, XlsxErrorCode, XlsxReadError};
use super::cell_value::{parse_cell_reference, parse_literal_value};
use crate::calculation::external_books::{ExternalBookContents, ExternalName, StoredCells};
use crate::workbook::SheetBuilder;
use crate::{
    CellAddress, CellContent, CellValue, DateSystem, NumberFormat, SheetId, SheetName,
    SheetVisibility,
};

const EXTERNAL_LINK: &[u8] = b"externalLink";

/// What the parts of one file may still hold.
pub(super) struct ExternalLinkBudget {
    pub(super) sheets: u64,
    pub(super) cells: u64,
    pub(super) text_bytes: u64,
}

struct PendingSheet {
    position: usize,
    cells: SheetBuilder,
    complete: bool,
}

struct PendingCell {
    address: Option<CellAddress>,
    cell_type: Box<str>,
    value: Option<String>,
}

/// Parses an external link part. A link to anything but a workbook, such as a DDE server, has no
/// sheets.
///
/// # Errors
///
/// Returns an [`XlsxReadError`] when the part is malformed or exceeds `limits` or `remaining`.
pub(super) fn parse(
    bytes: &[u8],
    source: &PartPath,
    limits: ReadLimits,
    remaining: &mut ExternalLinkBudget,
) -> Result<ExternalBookContents, XlsxReadError> {
    let mut xml = reader(bytes, limits);
    let mut buffer = Vec::new();
    let mut budget = XmlBudget::new(limits, source.source_id(), XlsxErrorCode::InvalidWorkbook);
    let mut state = State::default();
    let mut path = Vec::<Vec<u8>>::new();
    let mut saw_root = false;
    loop {
        let event = read_event(&mut xml, &mut buffer).map_err(|error| {
            budget
                .error(XlsxErrorCode::InvalidWorkbook)
                .with_cause(error)
        })?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                if empty {
                    budget.empty()?;
                } else {
                    budget.start()?;
                }
                let spreadsheet = is_spreadsheet_element(&xml, element.name(), &budget)?;
                let mut name = element.local_name().as_ref().as_bytes().to_vec();
                if path.is_empty() {
                    require_spreadsheet_element(spreadsheet, &name, EXTERNAL_LINK, &budget)?;
                    saw_root = true;
                }
                if !spreadsheet {
                    // An empty name matches no path below, for the element and what it holds.
                    name.clear();
                }
                let attributes = read_attributes(&element, &xml, &budget)?;
                path.push(name);
                state.start(&path, &attributes, &budget, remaining)?;
                if empty {
                    state.end(&path, &budget, remaining)?;
                    path.pop();
                }
            }
            Event::Text(text) => state.text(&path, &decode_text(&text)),
            Event::CData(text) => state.text(&path, &decode_cdata(&text)),
            Event::GeneralRef(reference) => {
                state.text(&path, &decode_reference(&reference, &budget)?);
            }
            Event::End(_) => {
                budget.end()?;
                state.end(&path, &budget, remaining)?;
                path.pop();
            }
            Event::DocType(_) => return Err(budget.error(XlsxErrorCode::ForbiddenXmlConstruct)),
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    budget.finish(saw_root)?;
    Ok(state.finish())
}

#[derive(Default)]
struct State {
    sheet_names: Vec<Box<str>>,
    names: Vec<ExternalName>,
    stored: BTreeMap<usize, StoredCells>,
    sheet: Option<PendingSheet>,
    cell: Option<PendingCell>,
    number_format: Arc<NumberFormat>,
}

/// The elements of `path` below the root's `<externalBook>`, or none outside of it.
fn below_book(path: &[Vec<u8>]) -> Vec<&[u8]> {
    match path {
        [_, book, rest @ ..] if book == b"externalBook" => rest.iter().map(Vec::as_slice).collect(),
        _ => Vec::new(),
    }
}

impl State {
    fn start(
        &mut self,
        path: &[Vec<u8>],
        attributes: &XmlAttributes,
        budget: &XmlBudget,
        remaining: &mut ExternalLinkBudget,
    ) -> Result<(), XlsxReadError> {
        let invalid = || budget.error(XlsxErrorCode::InvalidWorkbook);
        match below_book(path).as_slice() {
            [b"sheetNames", b"sheetName"] => {
                spend(
                    &mut remaining.sheets,
                    1,
                    XlsxErrorCode::TooManySheets,
                    budget,
                )?;
                let name = attributes.unqualified("val").ok_or_else(invalid)?;
                self.sheet_names.push(decode_xstring(name).into());
            }
            [b"definedNames", b"definedName"] => {
                let name = attributes.unqualified("name").ok_or_else(invalid)?;
                let Some(formula) = attributes.unqualified("refersTo") else {
                    return Ok(());
                };
                let formula = decode_xstring(formula);
                self.names.push(ExternalName {
                    name: decode_xstring(name).into(),
                    sheet: attributes
                        .unqualified("sheetId")
                        .map(|sheet| sheet.parse().map_err(|_| invalid()))
                        .transpose()?,
                    formula: formula.strip_prefix('=').unwrap_or(&formula).into(),
                });
            }
            [b"sheetDataSet", b"sheetData"] => {
                let position = attributes
                    .unqualified("sheetId")
                    .and_then(|sheet| sheet.parse::<usize>().ok())
                    .ok_or_else(invalid)?;
                let name = self.sheet_names.get(position).ok_or_else(invalid)?;
                let name = SheetName::new(name.as_ref()).map_err(|error| {
                    budget
                        .error(XlsxErrorCode::InvalidWorkbook)
                        .with_cause(error)
                })?;
                let id = SheetId::new(1).map_err(|error| {
                    budget
                        .error(XlsxErrorCode::InvalidWorkbook)
                        .with_cause(error)
                })?;
                self.sheet = Some(PendingSheet {
                    position,
                    cells: SheetBuilder::new(id, name, SheetVisibility::Visible),
                    complete: !matches!(attributes.unqualified("refreshError"), Some("1" | "true")),
                });
            }
            [b"sheetDataSet", b"sheetData", b"row", b"cell"] => {
                spend(&mut remaining.cells, 1, XlsxErrorCode::TooManyCells, budget)?;
                // Value metadata means that the cell held something its value does not spell, such
                // as a data type.
                let address = attributes
                    .unqualified("r")
                    .filter(|_| {
                        attributes
                            .unqualified("vm")
                            .is_none_or(|index| index == "0")
                    })
                    .and_then(|reference| parse_cell_reference(reference, budget).ok());
                self.cell = Some(PendingCell {
                    address,
                    cell_type: attributes.unqualified("t").unwrap_or("n").into(),
                    value: None,
                });
            }
            [b"sheetDataSet", b"sheetData", b"row", b"cell", b"v"] => {
                if let Some(cell) = &mut self.cell {
                    cell.value.get_or_insert_default();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn text(&mut self, path: &[Vec<u8>], text: &str) {
        if path.last().is_some_and(|name| name == b"v")
            && let Some(value) = self.cell.as_mut().and_then(|cell| cell.value.as_mut())
        {
            value.push_str(text);
        }
    }

    fn end(
        &mut self,
        path: &[Vec<u8>],
        budget: &XmlBudget,
        remaining: &mut ExternalLinkBudget,
    ) -> Result<(), XlsxReadError> {
        match below_book(path).as_slice() {
            [b"sheetDataSet", b"sheetData"] => {
                if let Some(sheet) = self.sheet.take() {
                    self.stored.insert(
                        sheet.position,
                        StoredCells {
                            sheet: sheet.cells.finish(),
                            complete: sheet.complete,
                        },
                    );
                }
            }
            [b"sheetDataSet", b"sheetData", b"row", b"cell"] => {
                let (Some(sheet), Some(cell)) = (&mut self.sheet, self.cell.take()) else {
                    return Ok(());
                };
                // The other cell types need parts of the linked workbook.
                let value = match cell.cell_type.as_ref() {
                    kind @ ("n" | "str" | "b" | "e") => parse_literal_value(
                        kind,
                        cell.value
                            .as_deref()
                            .filter(|value| kind == "str" || !value.is_empty()),
                        None,
                        None,
                        DateSystem::Excel1900,
                        budget,
                    )
                    .ok(),
                    _ => None,
                };
                let (Some(address), Some(value)) = (cell.address, value) else {
                    sheet.complete = false;
                    return Ok(());
                };
                if let Some(CellValue::Text(text)) = &value {
                    spend(
                        &mut remaining.text_bytes,
                        text.len() as u64,
                        XlsxErrorCode::TotalCellTextTooLarge,
                        budget,
                    )?;
                }
                sheet
                    .cells
                    .insert_shared_cell(
                        address,
                        Arc::new(CellContent::Literal(value.unwrap_or(CellValue::Blank))),
                        Arc::clone(&self.number_format),
                    )
                    .map_err(|error| {
                        budget
                            .error(XlsxErrorCode::InvalidWorkbook)
                            .with_cause(error)
                    })?;
            }
            _ => {}
        }
        Ok(())
    }

    fn finish(mut self) -> ExternalBookContents {
        ExternalBookContents {
            sheets: self
                .sheet_names
                .into_iter()
                .enumerate()
                .map(|(position, name)| (name, self.stored.remove(&position)))
                .collect(),
            names: self.names,
        }
    }
}

fn spend(
    remaining: &mut u64,
    amount: u64,
    code: XlsxErrorCode,
    budget: &XmlBudget,
) -> Result<(), XlsxReadError> {
    *remaining = remaining
        .checked_sub(amount)
        .ok_or_else(|| budget.error(code))?;
    Ok(())
}
