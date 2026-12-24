//! Parsing one formula as `SetFormula` would store it, without writing it to a workbook.

use std::ops::Range;

use super::CalculationLimits;
use super::ast::{Expr, SheetPrefix};
use super::error::{ERROR_PARSE_RESOURCE_LIMIT, ParseErrorCode};
use super::formula_rewrite::push_children;
use super::formula_storage::storage_formula_text;
use super::functions::{is_supported_function, normalize_name};
use super::lambda::OPTIONAL_PARAMETER_PREFIX;
use super::limits::CalculationLimitKind;
use super::parser::{ParseError, parse_formula_for_calculation, parse_formula_with_limits};
use super::scope::LOCAL_PREFIX;
use super::syntax::NodeSpanTree;
use crate::{DefinedNameScope, SheetId, ValidationError, WorkbookSnapshot};

/// Why a formula does not parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FormulaParseErrorCode {
    /// A character no token begins with.
    UnexpectedCharacter,
    /// A text literal without its closing quote.
    UnterminatedString,
    /// A quoted sheet name without its closing quote.
    UnterminatedSheetName,
    /// A `#` literal that is no Excel error.
    UnknownErrorLiteral,
    /// A structured reference without its closing bracket.
    UnterminatedStructuredReference,
    /// A token where the formula's grammar allows none of its kind.
    UnexpectedToken,
    /// The formula ends where the grammar needs more.
    UnexpectedEnd,
    /// A cell, column, or row reference outside the grid or malformed.
    InvalidReference,
    /// A range whose two ends are of different kinds.
    MismatchedRange,
    /// A malformed structured reference.
    InvalidStructuredReference,
    /// A malformed reference to another workbook.
    InvalidExternalReference,
    /// The formula exceeds a parse limit: its length, tokens, nodes, or nesting depth.
    ResourceLimitExceeded,
}

impl FormulaParseErrorCode {
    /// Returns the stable dotted code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnexpectedCharacter => ParseErrorCode::UnexpectedCharacter.as_str(),
            Self::UnterminatedString => ParseErrorCode::UnterminatedString.as_str(),
            Self::UnterminatedSheetName => ParseErrorCode::UnterminatedSheetName.as_str(),
            Self::UnknownErrorLiteral => ParseErrorCode::UnknownErrorLiteral.as_str(),
            Self::UnterminatedStructuredReference => {
                ParseErrorCode::UnterminatedStructuredReference.as_str()
            }
            Self::UnexpectedToken => ParseErrorCode::UnexpectedToken.as_str(),
            Self::UnexpectedEnd => ParseErrorCode::UnexpectedEnd.as_str(),
            Self::InvalidReference => ParseErrorCode::InvalidReference.as_str(),
            Self::MismatchedRange => ParseErrorCode::MismatchedRange.as_str(),
            Self::InvalidStructuredReference => ParseErrorCode::InvalidStructuredReference.as_str(),
            Self::InvalidExternalReference => ParseErrorCode::InvalidExternalReference.as_str(),
            Self::ResourceLimitExceeded => "formula.parse.resource_limit_exceeded",
        }
    }

    /// Returns a short human-readable description.
    pub const fn message(self) -> &'static str {
        match self {
            Self::UnexpectedCharacter => ParseErrorCode::UnexpectedCharacter.message(),
            Self::UnterminatedString => ParseErrorCode::UnterminatedString.message(),
            Self::UnterminatedSheetName => ParseErrorCode::UnterminatedSheetName.message(),
            Self::UnknownErrorLiteral => ParseErrorCode::UnknownErrorLiteral.message(),
            Self::UnterminatedStructuredReference => {
                ParseErrorCode::UnterminatedStructuredReference.message()
            }
            Self::UnexpectedToken => ParseErrorCode::UnexpectedToken.message(),
            Self::UnexpectedEnd => ParseErrorCode::UnexpectedEnd.message(),
            Self::InvalidReference => ParseErrorCode::InvalidReference.message(),
            Self::MismatchedRange => ParseErrorCode::MismatchedRange.message(),
            Self::InvalidStructuredReference => {
                ParseErrorCode::InvalidStructuredReference.message()
            }
            Self::InvalidExternalReference => ParseErrorCode::InvalidExternalReference.message(),
            Self::ResourceLimitExceeded => ERROR_PARSE_RESOURCE_LIMIT,
        }
    }

    const fn from_parse_error(error: &ParseError) -> Self {
        if error.limit.is_some() {
            return Self::ResourceLimitExceeded;
        }
        match error.code {
            ParseErrorCode::UnexpectedCharacter => Self::UnexpectedCharacter,
            ParseErrorCode::UnterminatedString => Self::UnterminatedString,
            ParseErrorCode::UnterminatedSheetName => Self::UnterminatedSheetName,
            ParseErrorCode::UnknownErrorLiteral => Self::UnknownErrorLiteral,
            ParseErrorCode::UnterminatedStructuredReference => {
                Self::UnterminatedStructuredReference
            }
            ParseErrorCode::UnexpectedToken => Self::UnexpectedToken,
            ParseErrorCode::UnexpectedEnd => Self::UnexpectedEnd,
            ParseErrorCode::InvalidReference => Self::InvalidReference,
            ParseErrorCode::MismatchedRange => Self::MismatchedRange,
            ParseErrorCode::InvalidStructuredReference => Self::InvalidStructuredReference,
            ParseErrorCode::InvalidExternalReference => Self::InvalidExternalReference,
        }
    }
}

/// Where and why a checked formula does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaParseError {
    code: FormulaParseErrorCode,
    span: Range<usize>,
    limit: Option<CalculationLimitKind>,
}

impl FormulaParseError {
    /// Returns why the formula does not parse.
    pub const fn code(&self) -> FormulaParseErrorCode {
        self.code
    }

    /// Returns the byte range of the checked text, leading `=` included, where parsing failed.
    pub fn span(&self) -> Range<usize> {
        self.span.clone()
    }

    /// Returns the exceeded limit, for [`FormulaParseErrorCode::ResourceLimitExceeded`].
    pub const fn limit(&self) -> Option<CalculationLimitKind> {
        self.limit
    }
}

/// Refuses `text`, a formula without its leading `=`, when an edit enters it and no limits would
/// let it calculate. One that only exceeds the default parse limits is accepted, since a
/// calculation may raise them.
///
/// # Errors
///
/// Returns [`ValidationError::FormulaSyntaxInvalid`].
pub(crate) fn validate_entered_formula(text: &str) -> Result<(), ValidationError> {
    match parse_formula_for_calculation(text, CalculationLimits::default()) {
        Err(error) if error.limit.is_none() => Err(ValidationError::FormulaSyntaxInvalid {
            parse_code: FormulaParseErrorCode::from_parse_error(&error),
            start: error.span.start,
            end: error.span.end,
        }),
        _ => Ok(()),
    }
}

/// A function a checked formula calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaCheckFunction {
    name: String,
    supported: bool,
}

impl FormulaCheckFunction {
    /// Returns the canonical uppercase name, without storage prefixes such as `_xlfn.`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns whether CellRune calculates the function.
    pub const fn supported(&self) -> bool {
        self.supported
    }
}

/// What a reference in a checked formula refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FormulaReferenceKind {
    /// A cell, range, whole column, or whole row of this workbook.
    Area,
    /// A name: a defined name, or a name the workbook does not define.
    Name,
    /// A structured reference to a table.
    Table,
    /// A reference into another workbook.
    External,
}

/// One reference a checked formula writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaCheckReference {
    kind: FormulaReferenceKind,
    text: String,
    sheet: Option<String>,
    end_sheet: Option<String>,
}

impl FormulaCheckReference {
    /// Returns what the reference refers to.
    pub const fn kind(&self) -> FormulaReferenceKind {
        self.kind
    }

    /// Returns the reference as the formula stores it, sheet qualifier included.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the sheet the reference reads: its qualifier, or for an unqualified area the
    /// checked sheet. A name or table reference without a qualifier has none.
    pub fn sheet(&self) -> Option<&str> {
        self.sheet.as_deref()
    }

    /// Returns the last sheet of a 3-D reference.
    pub fn end_sheet(&self) -> Option<&str> {
        self.end_sheet.as_deref()
    }
}

/// The result of checking one formula: why it does not parse, or what it calls and refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaCheck {
    parse_error: Option<FormulaParseError>,
    functions: Vec<FormulaCheckFunction>,
    references: Vec<FormulaCheckReference>,
}

impl FormulaCheck {
    /// Returns whether the formula parses.
    pub const fn parses(&self) -> bool {
        self.parse_error.is_none()
    }

    /// Returns why the formula does not parse, if it does not.
    pub const fn parse_error(&self) -> Option<&FormulaParseError> {
        self.parse_error.as_ref()
    }

    /// Returns each function the formula calls once, in the order of its first call. A call to
    /// a defined name is a name reference instead.
    pub fn functions(&self) -> &[FormulaCheckFunction] {
        &self.functions
    }

    /// Returns each distinct reference the formula writes once, in the order it is written.
    /// Locals of `LET` and `LAMBDA` are not references.
    pub fn references(&self) -> &[FormulaCheckReference] {
        &self.references
    }
}

/// Parses `formula`, user formula text with its leading `=`, as `SetFormula` would store it in
/// a cell of `sheet`, under the default parse limits, and writes nothing.
///
/// # Errors
///
/// Returns [`ValidationError::UserFormulaMissingLeadingEquals`] when `formula` does not begin
/// with `=`, or [`ValidationError::UnknownSheetId`] when the workbook has no sheet `sheet`.
pub fn check_formula(
    workbook: &WorkbookSnapshot,
    sheet: SheetId,
    formula: &str,
) -> Result<FormulaCheck, ValidationError> {
    let Some(authored) = formula.strip_prefix('=') else {
        return Err(ValidationError::UserFormulaMissingLeadingEquals);
    };
    let sheet_name = workbook
        .sheet_by_id(sheet)
        .ok_or(ValidationError::UnknownSheetId { value: sheet.get() })?
        .name()
        .as_str();
    if let Err(error) = parse_formula_with_limits(authored, CalculationLimits::default()) {
        return Ok(FormulaCheck {
            parse_error: Some(FormulaParseError {
                code: FormulaParseErrorCode::from_parse_error(&error),
                span: error.span.start + 1..error.span.end + 1,
                limit: error.limit,
            }),
            functions: Vec::new(),
            references: Vec::new(),
        });
    }
    // Stored text marks the locals of LET and LAMBDA, which are not references. Its added
    // prefixes can take it past a token or node limit the authored text fits; calculation would
    // then refuse the stored formula, so the check reports that over the whole formula.
    let stored = storage_formula_text(authored);
    let parsed = match parse_formula_with_limits(&stored, CalculationLimits::default()) {
        Ok(parsed) => parsed,
        Err(error) => {
            return Ok(FormulaCheck {
                parse_error: Some(FormulaParseError {
                    code: FormulaParseErrorCode::from_parse_error(&error),
                    span: 1..formula.len(),
                    limit: error.limit,
                }),
                functions: Vec::new(),
                references: Vec::new(),
            });
        }
    };
    let mut collector = Collector {
        workbook,
        sheet,
        sheet_name,
        source: &stored,
        functions: Vec::new(),
        references: Vec::new(),
    };
    let mut stack = vec![(parsed.root(), parsed.source_map().node_tree())];
    while let Some((expr, node)) = stack.pop() {
        collector.visit(expr, node);
        push_children(expr, node, &mut stack);
    }
    Ok(FormulaCheck {
        parse_error: None,
        functions: collector.functions,
        references: collector.references,
    })
}

struct Collector<'a> {
    workbook: &'a WorkbookSnapshot,
    sheet: SheetId,
    sheet_name: &'a str,
    source: &'a str,
    functions: Vec<FormulaCheckFunction>,
    references: Vec<FormulaCheckReference>,
}

impl Collector<'_> {
    fn visit(&mut self, expr: &Expr, node: &NodeSpanTree) {
        match expr {
            Expr::Ref(reference) => {
                let (sheet, end_sheet) = match &reference.sheet {
                    Some(prefix) => qualifier(prefix),
                    None => (Some(self.sheet_name.to_owned()), None),
                };
                self.reference(FormulaReferenceKind::Area, node, sheet, end_sheet);
            }
            Expr::QualifiedName { sheet, .. } => {
                let (sheet, end_sheet) = qualifier(sheet);
                self.reference(FormulaReferenceKind::Name, node, sheet, end_sheet);
            }
            Expr::Name(name) if !is_local(name) => {
                self.reference(FormulaReferenceKind::Name, node, None, None);
            }
            Expr::StructuredRef(_) => {
                self.reference(FormulaReferenceKind::Table, node, None, None);
            }
            Expr::ExternalReference(_) => {
                self.reference(FormulaReferenceKind::External, node, None, None);
            }
            Expr::Call { name, .. } if !is_local(name) => {
                if self.is_defined_name(name) {
                    let span = node.span();
                    let text = name_at(self.source, span.start, name);
                    self.push_reference(FormulaReferenceKind::Name, text, None, None);
                } else {
                    self.function(name);
                }
            }
            Expr::BuiltinCallable(callable) => self.function(callable.canonical_name()),
            _ => {}
        }
    }

    fn is_defined_name(&self, name: &str) -> bool {
        self.workbook
            .defined_name(DefinedNameScope::Sheet(self.sheet), name)
            .or_else(|| self.workbook.defined_name(DefinedNameScope::Workbook, name))
            .is_some()
    }

    fn function(&mut self, name: &str) {
        let name = normalize_name(name);
        if self.functions.iter().any(|function| function.name == name) {
            return;
        }
        let supported = is_supported_function(&name);
        self.functions
            .push(FormulaCheckFunction { name, supported });
    }

    fn reference(
        &mut self,
        kind: FormulaReferenceKind,
        node: &NodeSpanTree,
        sheet: Option<String>,
        end_sheet: Option<String>,
    ) {
        let span = node.span();
        let text = self.source[span.start..span.end].to_owned();
        self.push_reference(kind, text, sheet, end_sheet);
    }

    fn push_reference(
        &mut self,
        kind: FormulaReferenceKind,
        text: String,
        sheet: Option<String>,
        end_sheet: Option<String>,
    ) {
        let reference = FormulaCheckReference {
            kind,
            text,
            sheet,
            end_sheet,
        };
        if !self.references.contains(&reference) {
            self.references.push(reference);
        }
    }
}

fn qualifier(prefix: &SheetPrefix) -> (Option<String>, Option<String>) {
    (Some(prefix.name.clone()), prefix.end_name.clone())
}

fn is_local(name: &str) -> bool {
    // Stored text spells a local `_xlpm.x`, and `_xlop.x` where LAMBDA declares it optional.
    [LOCAL_PREFIX, OPTIONAL_PARAMETER_PREFIX]
        .iter()
        .any(|spelling| {
            name.get(..spelling.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(spelling))
        })
}

/// Returns the called name as written where a call's span begins.
fn name_at(source: &str, start: usize, name: &str) -> String {
    source
        .get(start..start + name.len())
        .filter(|written| written.eq_ignore_ascii_case(name))
        .unwrap_or(name)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{FormulaParseErrorCode, FormulaReferenceKind, check_formula};
    use crate::{
        DefinedName, DefinedNameScope, FormulaText, SheetId, SheetName, ValidationError,
        WorkbookDraft,
    };

    fn draft() -> (WorkbookDraft, SheetId) {
        let mut draft = WorkbookDraft::new();
        let sheet = draft.workbook().sheets()[0].id();
        draft
            .add_sheet(SheetName::new("Sheet2").expect("sheet name"))
            .expect("sheet added");
        for (name, formula) in [("Rate", "Sheet1!$B$1"), ("MyLambda", "LAMBDA(x,x+1)")] {
            draft
                .set_defined_name(
                    DefinedName::new(
                        name,
                        DefinedNameScope::Workbook,
                        FormulaText::from_user_input(format!("={formula}")).expect("formula"),
                        false,
                    )
                    .expect("defined name"),
                )
                .expect("defined name set");
        }
        (draft, sheet)
    }

    fn references(formula: &str) -> Vec<(FormulaReferenceKind, String, Option<String>)> {
        let (draft, sheet) = draft();
        check_formula(draft.workbook(), sheet, formula)
            .expect("checkable")
            .references()
            .iter()
            .map(|reference| {
                (
                    reference.kind(),
                    reference.text().to_owned(),
                    reference.sheet().map(str::to_owned),
                )
            })
            .collect()
    }

    #[test]
    fn a_formula_lists_its_functions_and_references_in_written_order() {
        let (draft, sheet) = draft();
        let check = check_formula(
            draft.workbook(),
            sheet,
            "=sum(Sheet2!A1:B2,c3,Rate,c3)+MyLambda(1)+XLOOKUP(1,T[c],T[d])+MYSTERY(Sheet1:Sheet2!D4)",
        )
        .expect("checkable");
        assert!(check.parses());
        let functions = check
            .functions()
            .iter()
            .map(|function| (function.name(), function.supported()))
            .collect::<Vec<_>>();
        assert_eq!(
            functions,
            [("SUM", true), ("XLOOKUP", true), ("MYSTERY", false)]
        );
        let listed = check
            .references()
            .iter()
            .map(|reference| {
                (
                    reference.kind(),
                    reference.text(),
                    reference.sheet(),
                    reference.end_sheet(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            listed,
            [
                (
                    FormulaReferenceKind::Area,
                    "Sheet2!A1:B2",
                    Some("Sheet2"),
                    None
                ),
                (FormulaReferenceKind::Area, "c3", Some("Sheet1"), None),
                (FormulaReferenceKind::Name, "Rate", None, None),
                (FormulaReferenceKind::Name, "MyLambda", None, None),
                (FormulaReferenceKind::Table, "T[c]", None, None),
                (FormulaReferenceKind::Table, "T[d]", None, None),
                (
                    FormulaReferenceKind::Area,
                    "Sheet1:Sheet2!D4",
                    Some("Sheet1"),
                    Some("Sheet2")
                ),
            ]
        );
    }

    #[test]
    fn locals_are_not_references_and_other_workbooks_are_external() {
        assert_eq!(
            references("=LET(x,A1,LAMBDA(y,[z],x+y+z)(2))+[Book.xlsx]Data!A1+Missing"),
            [
                (
                    FormulaReferenceKind::Area,
                    "A1".to_owned(),
                    Some("Sheet1".to_owned())
                ),
                (
                    FormulaReferenceKind::External,
                    "[Book.xlsx]Data!A1".to_owned(),
                    None
                ),
                (FormulaReferenceKind::Name, "Missing".to_owned(), None),
            ]
        );
    }

    #[test]
    fn a_formula_that_does_not_parse_reports_where_and_why() {
        let (draft, sheet) = draft();
        for (formula, code, span) in [
            ("=SUM(1,", FormulaParseErrorCode::UnexpectedEnd, 7..7),
            ("=1+\"abc", FormulaParseErrorCode::UnterminatedString, 3..7),
            ("=1+#BAD!", FormulaParseErrorCode::UnknownErrorLiteral, 3..4),
            ("=", FormulaParseErrorCode::UnexpectedEnd, 1..1),
        ] {
            let check = check_formula(draft.workbook(), sheet, formula).expect("checkable");
            let error = check.parse_error().expect("does not parse");
            assert_eq!((error.code(), error.span()), (code, span), "{formula}");
            assert!(check.functions().is_empty() && check.references().is_empty());
        }
        // Each `A1#` stores as `_xlfn.ANCHORARRAY(A1)`, past the token limit the authored text fits.
        let spills = format!("={}A1#", "A1#+".repeat(2_000));
        let check = check_formula(draft.workbook(), sheet, &spills).expect("checkable");
        let error = check
            .parse_error()
            .expect("its stored spelling is too long");
        assert_eq!(error.code(), FormulaParseErrorCode::ResourceLimitExceeded);
        assert_eq!(error.span(), 1..spills.len());
        let deep = format!("={}1{}", "(".repeat(300), ")".repeat(300));
        let check = check_formula(draft.workbook(), sheet, &deep).expect("checkable");
        let error = check.parse_error().expect("too deep");
        assert_eq!(error.code(), FormulaParseErrorCode::ResourceLimitExceeded);
        assert!(error.limit().is_some());
    }

    #[test]
    fn a_check_needs_a_leading_equals_sign_and_a_sheet() {
        let (draft, sheet) = draft();
        assert_eq!(
            check_formula(draft.workbook(), sheet, "SUM(1)"),
            Err(ValidationError::UserFormulaMissingLeadingEquals)
        );
        assert_eq!(
            check_formula(draft.workbook(), SheetId::new(99).expect("id"), "=1"),
            Err(ValidationError::UnknownSheetId { value: 99 })
        );
    }
}
