use super::super::error::detail;
use super::super::xml::{XmlAttributes, XmlBudget};
use super::super::xstring::{decode_xstring, decode_xstring_owned};
use super::super::{XlsxErrorCode, XlsxReadError};
use super::workbook_xml::SheetMetadata;
use std::collections::{BTreeMap, BTreeSet};

use crate::defined_name::is_built_in_name;
use crate::{DefinedName, DefinedNameScope, FormulaText};

const DEFINED_NAME: &[u8] = b"definedName";

#[derive(Debug)]
struct DefinedNameBuilder {
    depth: u64,
    name: Box<str>,
    local_sheet_index: Option<usize>,
    hidden: bool,
    formula: String,
}

#[derive(Debug, Default)]
pub(super) struct DefinedNamesState {
    saw_container: bool,
    current: Option<DefinedNameBuilder>,
    values: Vec<DefinedNameBuilder>,
}

impl DefinedNamesState {
    pub(super) fn begin_container(&mut self, budget: &XmlBudget) -> Result<(), XlsxReadError> {
        if std::mem::replace(&mut self.saw_container, true) {
            return Err(budget.error(XlsxErrorCode::InvalidDefinedName));
        }
        Ok(())
    }

    pub(super) fn begin(
        &mut self,
        attributes: &XmlAttributes,
        depth: u64,
        budget: &XmlBudget,
    ) -> Result<(), XlsxReadError> {
        if self.current.is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidDefinedName));
        }
        let count = self.values.len() as u64 + 1;
        if count > budget.limits().max_defined_names() {
            return Err(budget
                .error(XlsxErrorCode::TooManyDefinedNames)
                .with_observed(count));
        }
        let name = required(attributes.unqualified("name"), "name", budget)?;
        let local_sheet_index = attributes
            .unqualified("localSheetId")
            .map(|value| {
                value.parse::<usize>().map_err(|error| {
                    budget
                        .error(XlsxErrorCode::InvalidDefinedName)
                        .with_cause(error)
                })
            })
            .transpose()?;
        let hidden = parse_bool(attributes.unqualified("hidden"), false, budget)?;
        self.current = Some(DefinedNameBuilder {
            depth,
            name: decode_xstring(name).into(),
            local_sheet_index,
            hidden,
            formula: String::new(),
        });
        Ok(())
    }

    pub(super) fn append(&mut self, text: String, budget: &XmlBudget) -> Result<(), XlsxReadError> {
        let Some(current) = &mut self.current else {
            return Ok(());
        };
        let next_length = current.formula.len().saturating_add(text.len()) as u64;
        if next_length > budget.limits().max_formula_bytes() {
            return Err(budget
                .error(XlsxErrorCode::FormulaTooLarge)
                .with_observed(next_length));
        }
        current.formula.push_str(&text);
        Ok(())
    }

    pub(super) fn finish(
        &mut self,
        local_name: &[u8],
        depth: u64,
        budget: &XmlBudget,
    ) -> Result<(), XlsxReadError> {
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.depth == depth && local_name == DEFINED_NAME)
        {
            let value = self
                .current
                .take()
                .ok_or_else(|| budget.error(XlsxErrorCode::InvalidDefinedName))?;
            self.values.push(value);
        }
        Ok(())
    }

    /// Resolves the names read, leaving out each built-in name a later definition of its scope
    /// repeats, which LibreOffice writes: Excel 16.115.2 reads the last definition of
    /// `_xlnm.Print_Area` and `_xlnm._FilterDatabase` and saves only that one. The names left out
    /// are returned with the others. A repeated name that is not built in fails the workbook.
    pub(super) fn resolve(
        self,
        sheets: &[SheetMetadata],
        budget: &XmlBudget,
    ) -> Result<(Vec<DefinedName>, Vec<DefinedName>), XlsxReadError> {
        if self.current.is_some() {
            return Err(budget.error(XlsxErrorCode::InvalidDefinedName));
        }
        let names =
            self.values
                .into_iter()
                .map(|value| {
                    let scope = match value.local_sheet_index {
                        None => DefinedNameScope::Workbook,
                        Some(index) => DefinedNameScope::Sheet(
                            sheets
                                .get(index)
                                .ok_or_else(|| budget.error(XlsxErrorCode::InvalidDefinedName))?
                                .id,
                        ),
                    };
                    let formula = FormulaText::from_xlsx(decode_xstring_owned(value.formula))
                        .map_err(|error| {
                            budget
                                .error(XlsxErrorCode::InvalidDefinedName)
                                .with_cause(error)
                        })?;
                    DefinedName::new(value.name.into_string(), scope, formula, value.hidden)
                        .map_err(|error| {
                            budget
                                .error(XlsxErrorCode::InvalidDefinedName)
                                .with_cause(error)
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
        let mut last = BTreeMap::new();
        for (index, name) in names.iter().enumerate() {
            if is_built_in_name(name.name()) {
                last.insert((name.scope(), name.lookup_key()), index);
            }
        }
        let superseded = names
            .iter()
            .enumerate()
            .filter(|(index, name)| {
                last.get(&(name.scope(), name.lookup_key()))
                    .is_some_and(|last| last != index)
            })
            .map(|(index, _)| index)
            .collect::<BTreeSet<_>>();
        let (superseded, kept) = names
            .into_iter()
            .enumerate()
            .partition::<Vec<_>, _>(|(index, _)| superseded.contains(index));
        Ok((
            kept.into_iter().map(|(_, name)| name).collect(),
            superseded.into_iter().map(|(_, name)| name).collect(),
        ))
    }
}

fn required<'a>(
    value: Option<&'a str>,
    name: &str,
    budget: &XmlBudget,
) -> Result<&'a str, XlsxReadError> {
    match value {
        Some(value) if !value.is_empty() => Ok(value),
        _ => Err(budget
            .error(XlsxErrorCode::InvalidDefinedName)
            .with_detail(format!("{} {name}", detail::MISSING_ATTRIBUTE))),
    }
}

fn parse_bool(
    value: Option<&str>,
    default: bool,
    budget: &XmlBudget,
) -> Result<bool, XlsxReadError> {
    match value {
        None => Ok(default),
        Some("0" | "false") => Ok(false),
        Some("1" | "true") => Ok(true),
        Some(value) => Err(budget
            .error(XlsxErrorCode::InvalidDefinedName)
            .with_detail(value.to_owned())),
    }
}
