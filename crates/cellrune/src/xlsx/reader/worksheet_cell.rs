use std::sync::Arc;

use super::super::error::{compatibility, detail};
use super::super::xml::{XmlAttributes, XmlBudget};
use super::super::xstring::XstringDecoder;
use super::super::{XlsxErrorCode, XlsxReadError};
use super::PresentationCapture;
use super::cell_value::{parse_cell_reference, parse_literal_value, parse_shared_string_cell};
use super::formula_cell::{
    ArrayFormulaRanges, FormulaResultInput, RawFormula, SharedFormulaTable, finish_formula,
};
use super::metadata::CellMetadata;
use super::phonetic::{PhoneticItemBuilder, PhoneticReadBudget, parse_bool};
use super::worksheet::WorksheetResources;
use crate::workbook::SheetBuilder;
use crate::{
    CellAddress, CellContent, CellValue, Diagnostic, DiagnosticCode, DiagnosticSeverity,
    DocumentPresentation, FormulaMetadata, SavedResult, SheetId, SourceLocation,
};

const FORMULA: &[u8] = b"f";
const VALUE: &[u8] = b"v";
const INLINE_STRING: &[u8] = b"is";
const TEXT: &[u8] = b"t";
const PHONETIC_RUN: &[u8] = b"rPh";
const PHONETIC_PROPERTIES: &[u8] = b"phoneticPr";

#[derive(Debug)]
pub(super) struct CellBuilder {
    depth: u64,
    address: CellAddress,
    cell_type: Box<str>,
    style_index: usize,
    metadata_index: Option<u32>,
    value: Option<String>,
    inline_text: String,
    inline_present: bool,
    formula: Option<RawFormula>,
    formula_depth: Option<u64>,
    value_depth: Option<u64>,
    inline_depth: Option<u64>,
    text_depth: Option<u64>,
    text_decoder: XstringDecoder,
    phonetic_depth: Option<u64>,
    phonetics: Option<PhoneticItemBuilder>,
    explicit_phonetic_visibility: Option<bool>,
    capture: PresentationCapture,
    font_count: u32,
}

pub(super) struct CellFinishContext<'resource, 'state> {
    pub(super) resources: WorksheetResources<'resource>,
    pub(super) shared_formulas: &'state mut SharedFormulaTable,
    pub(super) array_ranges: &'state mut ArrayFormulaRanges,
    pub(super) total_formula_bytes: &'state mut u64,
    pub(super) total_cell_text_bytes: &'state mut u64,
    pub(super) sheet: &'state mut SheetBuilder,
    pub(super) presentation: &'state mut DocumentPresentation,
    pub(super) phonetic_budget: &'state mut PhoneticReadBudget,
    pub(super) budget: &'state XmlBudget,
}

impl CellBuilder {
    /// `implied` is the address a cell without the optional `r` takes: the position after the
    /// previous cell of its row.
    pub(super) fn begin(
        attributes: XmlAttributes,
        depth: u64,
        (row_number, implied): (Option<u32>, Option<CellAddress>),
        capture: PresentationCapture,
        font_count: u32,
        budget: &XmlBudget,
    ) -> Result<Self, XlsxReadError> {
        let address = match attributes.unqualified("r") {
            Some(reference) => {
                let address = parse_cell_reference(reference, budget)?;
                if row_number.is_some_and(|row| address.row().get() != row) {
                    return Err(budget
                        .error(XlsxErrorCode::InvalidCellReference)
                        .with_detail(reference.to_owned()));
                }
                address
            }
            None => implied.ok_or_else(|| {
                budget
                    .error(XlsxErrorCode::InvalidCellReference)
                    .with_detail(format!("{} r", detail::MISSING_ATTRIBUTE))
            })?,
        };
        let style_index = optional_usize(
            attributes.unqualified("s"),
            XlsxErrorCode::InvalidStyleIndex,
            budget,
        )?
        .unwrap_or(0);
        let metadata_index = optional_u32(
            attributes.unqualified("cm"),
            XlsxErrorCode::InvalidCellMetadata,
            budget,
        )?;
        let cell_type = attributes.unqualified("t").unwrap_or("n");
        let explicit_phonetic_visibility = if capture == PresentationCapture::Document {
            attributes
                .unqualified("ph")
                .map(|value| parse_bool(value, budget))
                .transpose()?
        } else {
            None
        };
        Ok(Self {
            depth,
            address,
            cell_type: cell_type.to_owned().into_boxed_str(),
            style_index,
            metadata_index,
            value: None,
            inline_text: String::new(),
            inline_present: false,
            formula: None,
            formula_depth: None,
            value_depth: None,
            inline_depth: None,
            text_depth: None,
            text_decoder: XstringDecoder::default(),
            phonetic_depth: None,
            phonetics: (capture == PresentationCapture::Document)
                .then(PhoneticItemBuilder::default),
            explicit_phonetic_visibility,
            capture,
            font_count,
        })
    }

    pub(super) const fn depth(&self) -> u64 {
        self.depth
    }

    pub(super) const fn address(&self) -> CellAddress {
        self.address
    }

    pub(super) fn process_start(
        &mut self,
        local_name: &[u8],
        depth: u64,
        attributes: XmlAttributes,
        budget: &XmlBudget,
    ) -> Result<(), XlsxReadError> {
        if self.formula_depth.is_some() || self.value_depth.is_some() {
            return Err(budget.error(if self.formula_depth.is_some() {
                XlsxErrorCode::InvalidFormulaMetadata
            } else {
                XlsxErrorCode::InvalidCellValue
            }));
        }
        if local_name == FORMULA && depth == self.depth + 1 {
            self.begin_formula(attributes, Some(depth), budget)?;
        } else if local_name == VALUE && depth == self.depth + 1 {
            self.begin_value(Some(depth), budget)?;
        } else if local_name == INLINE_STRING && depth == self.depth + 1 {
            self.begin_inline(Some(depth), budget)?;
        } else if self.inline_depth.is_some()
            && local_name == PHONETIC_RUN
            && self.phonetic_depth.is_none()
        {
            self.phonetic_depth = Some(depth);
            if self.capture == PresentationCapture::Document {
                self.phonetics
                    .as_mut()
                    .ok_or_else(|| budget.error(XlsxErrorCode::InvalidPhoneticMetadata))?
                    .begin_run(&attributes, budget.limits(), budget)?;
            }
        } else if self.inline_depth.is_some()
            && local_name == PHONETIC_PROPERTIES
            && self.phonetic_depth.is_none()
            && self.capture == PresentationCapture::Document
        {
            self.phonetics
                .as_mut()
                .ok_or_else(|| budget.error(XlsxErrorCode::InvalidPhoneticMetadata))?
                .set_properties(&attributes, self.font_count, budget)?;
        } else if self.inline_depth.is_some()
            && local_name == TEXT
            && self.text_depth.replace(depth).is_some()
        {
            return Err(budget.error(XlsxErrorCode::InvalidCellValue));
        }
        Ok(())
    }

    pub(super) fn process_empty(
        &mut self,
        local_name: &[u8],
        depth: u64,
        attributes: XmlAttributes,
        budget: &XmlBudget,
    ) -> Result<(), XlsxReadError> {
        if local_name == FORMULA && depth == self.depth + 1 {
            self.begin_formula(attributes, None, budget)?;
        } else if local_name == VALUE && depth == self.depth + 1 {
            self.begin_value(None, budget)?;
        } else if local_name == INLINE_STRING && depth == self.depth + 1 {
            self.begin_inline(None, budget)?;
        } else if self.inline_depth.is_some() && local_name == PHONETIC_RUN {
            if self.capture == PresentationCapture::Document {
                let builder = self
                    .phonetics
                    .as_mut()
                    .ok_or_else(|| budget.error(XlsxErrorCode::InvalidPhoneticMetadata))?;
                builder.begin_run(&attributes, budget.limits(), budget)?;
                builder.finish_run(budget)?;
            }
        } else if self.inline_depth.is_some()
            && local_name == PHONETIC_PROPERTIES
            && self.capture == PresentationCapture::Document
        {
            self.phonetics
                .as_mut()
                .ok_or_else(|| budget.error(XlsxErrorCode::InvalidPhoneticMetadata))?
                .set_properties(&attributes, self.font_count, budget)?;
        }
        Ok(())
    }

    pub(super) fn append(&mut self, text: String, budget: &XmlBudget) -> Result<(), XlsxReadError> {
        if self.formula_depth.is_some() {
            self.formula
                .as_mut()
                .ok_or_else(|| budget.error(XlsxErrorCode::InvalidFormulaMetadata))?
                .append(text, budget)
        } else if self.value_depth.is_some() {
            self.value
                .as_mut()
                .ok_or_else(|| budget.error(XlsxErrorCode::InvalidCellValue))?
                .push_str(&text);
            Ok(())
        } else if self.text_depth.is_some() {
            let decoded = self.text_decoder.push(&text);
            self.append_inline_text(decoded, budget)
        } else {
            Ok(())
        }
    }

    fn append_inline_text(
        &mut self,
        text: String,
        budget: &XmlBudget,
    ) -> Result<(), XlsxReadError> {
        if self.phonetic_depth.is_some() {
            if self.capture == PresentationCapture::Document {
                self.phonetics
                    .as_mut()
                    .ok_or_else(|| budget.error(XlsxErrorCode::InvalidPhoneticMetadata))?
                    .append_run_text(text, budget.limits(), budget)?;
            }
        } else {
            self.inline_text.push_str(&text);
        }
        Ok(())
    }

    pub(super) fn process_end(
        &mut self,
        local_name: &[u8],
        depth: u64,
        budget: &XmlBudget,
    ) -> Result<(), XlsxReadError> {
        if self.formula_depth == Some(depth) && local_name == FORMULA {
            self.formula_depth = None;
        }
        if self.value_depth == Some(depth) && local_name == VALUE {
            self.value_depth = None;
        }
        if self.text_depth == Some(depth) && local_name == TEXT {
            self.text_depth = None;
            let decoded = self.text_decoder.finish();
            self.append_inline_text(decoded, budget)?;
        }
        if self.phonetic_depth == Some(depth) && local_name == PHONETIC_RUN {
            if self.capture == PresentationCapture::Document {
                self.phonetics
                    .as_mut()
                    .ok_or_else(|| budget.error(XlsxErrorCode::InvalidPhoneticMetadata))?
                    .finish_run(budget)?;
            }
            self.phonetic_depth = None;
        }
        if self.inline_depth == Some(depth) && local_name == INLINE_STRING {
            self.inline_depth = None;
        }
        Ok(())
    }

    pub(super) fn finish(self, context: CellFinishContext<'_, '_>) -> Result<(), XlsxReadError> {
        let CellFinishContext {
            resources,
            shared_formulas,
            array_ranges,
            total_formula_bytes,
            total_cell_text_bytes,
            sheet,
            presentation,
            phonetic_budget,
            budget,
        } = context;
        let sheet_id = sheet.id();
        // A textless `<f>` inside an array formula's range is that formula's cell, which holds its
        // saved value like any cell of the range without a `<f>`.
        let address = self.address;
        let formula = self
            .formula
            .filter(|formula| !(formula.is_textless_normal() && array_ranges.contains(address)));
        let had_formula = formula.is_some();
        let inline_text = self.inline_present.then_some(self.inline_text.as_str());
        // `<v/>` holds an empty `ST_Xstring`, which leaves a literal cell of a type other than text
        // without a value.
        let literal_value = self.value.as_deref().filter(|value| {
            !value.is_empty() || matches!(self.cell_type.as_ref(), "str" | "inlineStr")
        });
        let content = match formula {
            Some(formula) => {
                let dynamic_array =
                    resolve_dynamic_array(self.metadata_index, resources.cell_metadata, budget)?;
                let formula = finish_formula(
                    formula,
                    FormulaResultInput {
                        address: self.address,
                        cell_type: &self.cell_type,
                        raw_value: self.value.as_deref(),
                        inline_text,
                        shared_strings: resources.shared_strings,
                        date_system: resources.date_system,
                        dynamic_array,
                    },
                    shared_formulas,
                    budget,
                )?;
                charge_formula_bytes(&formula, total_formula_bytes, budget)?;
                match formula.metadata() {
                    FormulaMetadata::Array { range, .. }
                    | FormulaMetadata::DynamicArray {
                        range: Some(range), ..
                    } => array_ranges.insert(*range),
                    _ => {}
                }
                Some(Arc::new(CellContent::Formula(formula)))
            }
            None => {
                resolve_dynamic_array(self.metadata_index, resources.cell_metadata, budget)?;
                if self.cell_type.as_ref() == "s" {
                    parse_shared_string_cell(literal_value, resources.shared_strings, budget)?
                } else {
                    parse_literal_value(
                        &self.cell_type,
                        literal_value,
                        inline_text,
                        resources.shared_strings,
                        resources.date_system,
                        budget,
                    )?
                    .map(|value| Arc::new(CellContent::Literal(value)))
                }
            }
        };
        charge_cell_text_bytes(content.as_deref(), total_cell_text_bytes, budget)?;
        let mut annotation = None;
        let mut overlaps_or_reorders = false;
        if self.capture == PresentationCapture::Document {
            if self.inline_present {
                let completed = self
                    .phonetics
                    .ok_or_else(|| budget.error(XlsxErrorCode::InvalidPhoneticMetadata))?
                    .finish(&self.inline_text, phonetic_budget, budget.limits(), budget)?;
                if let Some(completed) = completed {
                    annotation = Some(completed.annotation);
                    overlaps_or_reorders = completed.overlaps_or_reorders;
                }
            } else if !had_formula && self.cell_type.as_ref() == "s" {
                let index = shared_string_index(literal_value, budget)?;
                if let (Some(shared_strings), Some(index)) = (resources.shared_strings, index)
                    && let Some((shared_annotation, overlaps)) = shared_strings.annotation(index)
                {
                    annotation = Some(shared_annotation);
                    overlaps_or_reorders = overlaps;
                }
            }
        }
        if annotation.is_some()
            && !matches!(
                content.as_deref(),
                Some(CellContent::Literal(CellValue::Text(_)))
            )
        {
            return Err(budget.error(XlsxErrorCode::InvalidPhoneticMetadata));
        }
        if annotation.is_some() {
            phonetic_budget.charge_cell(budget.limits(), budget)?;
        }
        if overlaps_or_reorders {
            push_overlap_diagnostic(presentation, sheet_id, self.address, budget)?;
        }
        presentation.source_cell_phonetics(
            sheet_id,
            self.address,
            annotation,
            self.explicit_phonetic_visibility,
        );
        let Some(content) = content else {
            // A value written here later keeps the style this blank cell carries. A blank cell's
            // style was never resolved before, so one naming no `cellXfs` entry records nothing.
            if self.capture == PresentationCapture::Document
                && let Some(number_format) = resources.styles.format(self.style_index)
            {
                sheet.new_cell_styles_mut().insert_blank_cell(
                    self.address,
                    self.style_index,
                    number_format,
                );
            }
            return Ok(());
        };
        let number_format = resources
            .styles
            .format(self.style_index)
            .map(Arc::clone)
            .ok_or_else(|| {
                budget
                    .error(XlsxErrorCode::InvalidStyleIndex)
                    .with_detail(self.style_index.to_string())
            })?;
        if self.capture == PresentationCapture::Document && self.style_index != 0 {
            sheet
                .new_cell_styles_mut()
                .insert_valued_cell(self.address, self.style_index);
        }
        sheet
            .insert_shared_cell(self.address, content, number_format)
            .map_err(|error| {
                budget
                    .error(XlsxErrorCode::InvalidWorksheet)
                    .with_cause(error)
            })
    }

    fn begin_formula(
        &mut self,
        attributes: XmlAttributes,
        depth: Option<u64>,
        budget: &XmlBudget,
    ) -> Result<(), XlsxReadError> {
        if self.formula.is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidFormulaMetadata));
        }
        self.formula = Some(RawFormula::parse(&attributes, budget)?);
        self.formula_depth = depth;
        Ok(())
    }

    fn begin_value(&mut self, depth: Option<u64>, budget: &XmlBudget) -> Result<(), XlsxReadError> {
        if self.value.is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidCellValue));
        }
        self.value = Some(String::new());
        self.value_depth = depth;
        Ok(())
    }

    fn begin_inline(
        &mut self,
        depth: Option<u64>,
        budget: &XmlBudget,
    ) -> Result<(), XlsxReadError> {
        if self.inline_present {
            return Err(budget.error(XlsxErrorCode::InvalidCellValue));
        }
        self.inline_present = true;
        self.inline_depth = depth;
        Ok(())
    }
}

fn charge_formula_bytes(
    formula: &crate::FormulaCell,
    total_formula_bytes: &mut u64,
    budget: &XmlBudget,
) -> Result<(), XlsxReadError> {
    let text_bytes = formula.text().map_or(0, |text| text.as_str().len() as u64);
    *total_formula_bytes = total_formula_bytes.saturating_add(text_bytes);
    if *total_formula_bytes > budget.limits().max_total_formula_bytes() {
        return Err(budget
            .error(XlsxErrorCode::TotalFormulaBytesTooLarge)
            .with_observed(*total_formula_bytes));
    }
    Ok(())
}

/// Charges the text a cell materializes, so repeated shared-string references cannot amplify a
/// small package into unbounded allocation.
fn charge_cell_text_bytes(
    content: Option<&CellContent>,
    total_cell_text_bytes: &mut u64,
    budget: &XmlBudget,
) -> Result<(), XlsxReadError> {
    let text = match content {
        Some(CellContent::Literal(CellValue::Text(text))) => text,
        Some(CellContent::Formula(formula)) => match formula.saved_result() {
            SavedResult::Present(CellValue::Text(text)) => text,
            _ => return Ok(()),
        },
        _ => return Ok(()),
    };
    *total_cell_text_bytes = total_cell_text_bytes.saturating_add(text.len() as u64);
    if *total_cell_text_bytes > budget.limits().max_total_cell_text_bytes() {
        return Err(budget
            .error(XlsxErrorCode::TotalCellTextTooLarge)
            .with_observed(*total_cell_text_bytes));
    }
    Ok(())
}

fn shared_string_index(
    raw_index: Option<&str>,
    budget: &XmlBudget,
) -> Result<Option<usize>, XlsxReadError> {
    raw_index
        .map(|value| {
            value.trim().parse::<usize>().map_err(|error| {
                budget
                    .error(XlsxErrorCode::InvalidCellValue)
                    .with_cause(error)
            })
        })
        .transpose()
}

fn push_overlap_diagnostic(
    presentation: &mut DocumentPresentation,
    sheet_id: SheetId,
    address: CellAddress,
    budget: &XmlBudget,
) -> Result<(), XlsxReadError> {
    let code = DiagnosticCode::new(compatibility::PHONETIC_OVERLAP_CODE).map_err(|error| {
        budget
            .error(XlsxErrorCode::InvalidPhoneticMetadata)
            .with_cause(error)
    })?;
    let diagnostic = Diagnostic::new(
        code,
        DiagnosticSeverity::Warning,
        compatibility::PHONETIC_OVERLAP_MESSAGE,
        Some(SourceLocation::cell(
            budget.source_id().clone(),
            sheet_id,
            address,
        )),
    )
    .map_err(|error| {
        budget
            .error(XlsxErrorCode::InvalidPhoneticMetadata)
            .with_cause(error)
    })?;
    presentation.push_diagnostic(diagnostic);
    Ok(())
}

fn resolve_dynamic_array(
    metadata_index: Option<u32>,
    cell_metadata: Option<&CellMetadata>,
    budget: &XmlBudget,
) -> Result<bool, XlsxReadError> {
    let Some(index) = metadata_index else {
        return Ok(false);
    };
    let metadata = cell_metadata.ok_or_else(|| {
        budget
            .error(XlsxErrorCode::InvalidCellMetadata)
            .with_detail(detail::METADATA_PART_REQUIRED)
    })?;
    metadata
        .is_dynamic_array(index)
        .ok_or_else(|| budget.error(XlsxErrorCode::InvalidCellMetadata))
}

fn optional_usize(
    value: Option<&str>,
    code: XlsxErrorCode,
    budget: &XmlBudget,
) -> Result<Option<usize>, XlsxReadError> {
    value
        .map(|value| {
            value
                .parse::<usize>()
                .map_err(|error| budget.error(code).with_cause(error))
        })
        .transpose()
}

fn optional_u32(
    value: Option<&str>,
    code: XlsxErrorCode,
    budget: &XmlBudget,
) -> Result<Option<u32>, XlsxReadError> {
    value
        .map(|value| {
            value
                .parse::<u32>()
                .map_err(|error| budget.error(code).with_cause(error))
        })
        .transpose()
}
