//! The values that cells of other workbooks had when this workbook last read them.
//!
//! A workbook stores, for each workbook it links to, the cells its formulas refer to. Formulas read
//! those cells as they read a worksheet; the linked workbook itself is never opened.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::ast::{
    Expr, ExternalReferenceTarget, ExternalWorkbookReference, RefBody, Reference, SheetPrefix,
};
use super::identity::SemanticHash;
use super::limits::CalculationLimits;
use super::parser::{ParseError, parse_formula_for_calculation};
use super::reference_resolution::reference_bounds;
use super::syntax::ParsedFormula;
use super::value::ErrorKind;
use crate::defined_name::case_insensitive_key;
use crate::{Sheet, WorkbookSnapshot};

/// The sheet index of the first stored sheet of a linked workbook. It lies above every worksheet's
/// index, so adding or removing worksheets never moves it.
const FIRST_EXTERNAL_SHEET: usize = 1 << 30;

/// Most areas recorded for the stored sheets of one workbook, which bounds what formulas over many
/// linked sheets can take. References past it are calculated only where every cell is stored.
const MAX_RECORDED_AREAS: usize = 1 << 20;

/// First and last row, then first and last column, of an area of a stored sheet.
type Area = (u32, u32, u32, u32);

/// The linked workbooks of a workbook, in the order `[1]`, `[2]`, … name them.
#[derive(Debug, Default)]
pub(crate) struct ExternalBooks {
    books: Vec<ExternalBook>,
    /// The sheets of every book, in book order and then in the book's tab order.
    sheets: Vec<ExternalSheet>,
    /// A digest of everything above that decides a result.
    fingerprint: [u8; 32],
}

/// What a workbook stores about one linked workbook.
#[derive(Debug, Default)]
pub(crate) struct ExternalBookContents {
    /// Sheet names in tab order, with the stored cells of the sheets that have any data.
    pub(crate) sheets: Vec<(Box<str>, Option<StoredCells>)>,
    pub(crate) names: Vec<ExternalName>,
}

/// The stored cells of one sheet.
#[derive(Debug)]
pub(crate) struct StoredCells {
    pub(crate) sheet: Sheet,
    /// Whether every cell that is not stored was blank. It is not known when the last refresh
    /// failed or a stored cell does not read.
    pub(crate) complete: bool,
}

/// A defined name of a linked workbook.
#[derive(Debug)]
pub(crate) struct ExternalName {
    pub(crate) name: Box<str>,
    /// The position of the sheet the name belongs to, or `None` for a workbook-scope name.
    pub(crate) sheet: Option<usize>,
    /// The name's formula without its equals sign.
    pub(crate) formula: Box<str>,
}

#[derive(Debug)]
struct ExternalBook {
    /// The book's sheets within [`ExternalBooks::sheets`].
    sheets: Range<usize>,
    /// Positions within [`ExternalBooks::sheets`] by sheet name.
    sheet_positions: BTreeMap<Box<str>, usize>,
    /// Name formulas by the position of the sheet they belong to and their name.
    names: BTreeMap<(Option<usize>, Box<str>), Box<str>>,
}

#[derive(Debug)]
struct ExternalSheet {
    name: Box<str>,
    stored: Option<StoredCells>,
    /// The areas the file's own formulas refer to, whose cells it stores unless they are blank.
    areas: BTreeSet<Area>,
}

impl ExternalBooks {
    /// Gathers the linked workbooks of a file whose cells and defined names hold `formulas`.
    pub(crate) fn new<'formula>(
        contents: Vec<ExternalBookContents>,
        formulas: impl Iterator<Item = &'formula str>,
    ) -> Self {
        let mut books = Self::default();
        for book in contents {
            let first = books.sheets.len();
            let mut sheet_positions = BTreeMap::new();
            for (name, stored) in book.sheets {
                sheet_positions.insert(
                    case_insensitive_key(&name).into_boxed_str(),
                    books.sheets.len(),
                );
                books.sheets.push(ExternalSheet {
                    name,
                    stored,
                    areas: BTreeSet::new(),
                });
            }
            books.books.push(ExternalBook {
                sheets: first..books.sheets.len(),
                sheet_positions,
                names: book
                    .names
                    .into_iter()
                    .map(|name| {
                        let key = case_insensitive_key(&name.name).into_boxed_str();
                        let sheet = name.sheet.map(|sheet| first.saturating_add(sheet));
                        ((sheet, key), name.formula)
                    })
                    .collect(),
            });
        }
        if books.sheets.iter().any(|sheet| sheet.stored.is_some()) {
            books.record_areas(formulas);
        }
        books.fingerprint = books.semantic_fingerprint();
        books
    }

    pub(super) const fn fingerprint(&self) -> &[u8; 32] {
        &self.fingerprint
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.books.is_empty()
    }

    /// Records the areas that `formulas` and the linked workbooks' names refer to.
    fn record_areas<'formula>(&mut self, formulas: impl Iterator<Item = &'formula str>) {
        let mut areas = BTreeSet::new();
        let mut record = |sheets: Range<usize>, body: &RefBody| {
            if areas.len().saturating_add(sheets.len()) <= MAX_RECORDED_AREAS {
                areas.extend(sheets.map(|sheet| (sheet, area(body))));
            }
        };
        for formula in formulas.filter(|formula| mentions_linked_workbook(formula)) {
            let Ok(mut parsed) =
                parse_formula_for_calculation(formula, CalculationLimits::default())
            else {
                continue;
            };
            for_each_external_reference(parsed.root_mut(), |reference| {
                if let ExternalReferenceTarget::Reference(body) = &reference.target
                    && let Some((_, sheets)) = self.referenced_sheets(reference)
                {
                    record(sheets, body);
                }
                None
            });
        }
        for book in &self.books {
            for formula in book.names.values() {
                if let Some(NameTarget::Cells { sheets, body, .. }) = book.name_target(formula) {
                    record(sheets, &body);
                }
            }
        }
        for (sheet, area) in areas {
            self.sheets[sheet].areas.insert(area);
        }
    }

    /// Returns the stored sheet at `index`, the index [`Self::sheet_index`] gave it.
    pub(crate) fn sheet(&self, index: usize) -> Option<&Sheet> {
        let position = index.checked_sub(FIRST_EXTERNAL_SHEET)?;
        Some(&self.sheets.get(position)?.stored.as_ref()?.sheet)
    }

    /// Returns the sheet index of `name`, spelled `[1]Sheet`, when the workbook stores it.
    pub(super) fn sheet_index(&self, name: &str) -> Option<usize> {
        let (book, sheet) = name.split_at_checked(name.rfind(']')? + 1)?;
        let position = self
            .book(book)?
            .1
            .sheet_positions
            .get(case_insensitive_key(sheet).as_str())?;
        FIRST_EXTERNAL_SHEET.checked_add(*position)
    }

    /// The number of the linked workbook `prefix`, such as `[1]`, names, and that workbook.
    fn book(&self, prefix: &str) -> Option<(usize, &ExternalBook)> {
        let number = prefix
            .strip_prefix('[')?
            .strip_suffix(']')?
            .parse::<usize>()
            .ok()?;
        Some((number, self.books.get(number.checked_sub(1)?)?))
    }

    /// The linked workbook's number and the positions of the sheets `reference` names.
    fn referenced_sheets(
        &self,
        reference: &ExternalWorkbookReference,
    ) -> Option<(usize, Range<usize>)> {
        let (number, book) = self.book(&reference.workbook)?;
        let sheets =
            book.sheet_range(reference.sheet.as_deref()?, reference.sheet_end.as_deref())?;
        Some((number, sheets))
    }

    /// Turns the references to linked workbooks whose cells are stored into references that
    /// calculation resolves. The others stay as they are and cannot be calculated.
    fn bind(&self, root: &mut Expr) {
        for_each_external_reference(root, |reference| match &reference.target {
            ExternalReferenceTarget::Reference(body) => {
                let (number, sheets) = self.referenced_sheets(reference)?;
                self.stored_reference(number, sheets, body, reference.sheet_end.is_some())
            }
            ExternalReferenceTarget::DefinedName(name) => {
                let (number, book) = self.book(&reference.workbook)?;
                let scope = match &reference.sheet {
                    Some(sheet) => Some(book.sheet_range(sheet, None)?.start),
                    None => None,
                };
                let key = (scope, case_insensitive_key(name).into_boxed_str());
                match book.name_target(book.names.get(&key)?)? {
                    NameTarget::Cells {
                        sheets,
                        body,
                        sheet_span,
                    } => self.stored_reference(number, sheets, &body, sheet_span),
                    NameTarget::Error(kind) => Some(Expr::ErrorLit(kind)),
                }
            }
            ExternalReferenceTarget::StructuredReference(_) => None,
        });
    }

    fn stored_reference(
        &self,
        book: usize,
        sheets: Range<usize>,
        body: &RefBody,
        sheet_span: bool,
    ) -> Option<Expr> {
        let area = area(body);
        let members = self.sheets.get(sheets)?;
        let (first, last) = (members.first()?, members.last()?);
        members.iter().all(|sheet| sheet.stores(&area)).then(|| {
            Expr::Ref(Reference {
                sheet: Some(Box::new(SheetPrefix {
                    name: format!("[{book}]{}", first.name),
                    end_name: sheet_span.then(|| format!("[{book}]{}", last.name)),
                    quoted: true,
                })),
                body: *body,
            })
        })
    }

    fn semantic_fingerprint(&self) -> [u8; 32] {
        let mut hash = SemanticHash::new();
        hash.usize(self.books.len());
        for book in &self.books {
            hash.usize(book.sheets.len());
            for member in &self.sheets[book.sheets.clone()] {
                hash.string(&member.name);
                let Some(stored) = &member.stored else {
                    hash.u8(0);
                    continue;
                };
                hash.u8(if stored.complete { 2 } else { 1 });
                hash.bytes(
                    &stored
                        .sheet
                        .semantic_fingerprint_cancellable(&|| false)
                        .expect("non-cancellable fingerprinting cannot be cancelled"),
                );
                hash.usize(member.areas.len());
                for (row_start, row_end, column_start, column_end) in &member.areas {
                    for bound in [row_start, row_end, column_start, column_end] {
                        hash.u32(*bound);
                    }
                }
            }
            hash.usize(book.names.len());
            for ((scope, name), formula) in &book.names {
                hash.usize(scope.map_or(0, |sheet| sheet + 1));
                hash.string(name);
                hash.string(formula);
            }
        }
        hash.finish()
    }
}

/// What a defined name of a linked workbook refers to.
enum NameTarget {
    Cells {
        sheets: Range<usize>,
        body: RefBody,
        sheet_span: bool,
    },
    /// Excel stores `#REF!` for a name that is a constant or a formula.
    Error(ErrorKind),
}

impl ExternalBook {
    fn sheet_range(&self, first: &str, last: Option<&str>) -> Option<Range<usize>> {
        let position = |name: &str| {
            self.sheet_positions
                .get(case_insensitive_key(name).as_str())
                .copied()
        };
        let first = position(first)?;
        let last = last.map_or(Some(first), position)?;
        Some(first.min(last)..first.max(last) + 1)
    }

    fn name_target(&self, formula: &str) -> Option<NameTarget> {
        let parsed = parse_formula_for_calculation(formula, CalculationLimits::default()).ok()?;
        match parsed.root() {
            Expr::Ref(reference) => {
                let sheet = reference.sheet.as_deref()?;
                Some(NameTarget::Cells {
                    sheets: self.sheet_range(&sheet.name, sheet.end_name.as_deref())?,
                    body: reference.body,
                    sheet_span: sheet.end_name.is_some(),
                })
            }
            Expr::ErrorLit(kind) => Some(NameTarget::Error(*kind)),
            _ => None,
        }
    }
}

impl ExternalSheet {
    /// Whether the value of every cell of `area` is known: each is stored, or the file's formulas
    /// refer to it, so that not being stored means it was blank.
    fn stores(&self, area: &Area) -> bool {
        let Some(stored) = &self.stored else {
            return false;
        };
        let (row_start, row_end, column_start, column_end) = *area;
        if stored.complete
            && (self.areas.contains(area)
                || self.areas.iter().any(|known| {
                    known.0 <= row_start
                        && row_end <= known.1
                        && known.2 <= column_start
                        && column_end <= known.3
                }))
        {
            return true;
        }
        let cells =
            (u64::from(row_end - row_start) + 1) * (u64::from(column_end - column_start) + 1);
        cells <= stored.sheet.len() as u64
            && stored
                .sheet
                .cells_in(row_start..=row_end, column_start..=column_end)
                .count() as u64
                == cells
    }
}

fn area(body: &RefBody) -> Area {
    let (row_start, column_start, row_end, column_end, _) = reference_bounds(body);
    (row_start, row_end, column_start, column_end)
}

/// Reports whether `formula` may spell a linked workbook as Excel saves it, `[1]`.
fn mentions_linked_workbook(formula: &str) -> bool {
    formula
        .as_bytes()
        .windows(2)
        .any(|pair| pair[0] == b'[' && pair[1].is_ascii_digit())
}

/// Calls `replace` with each reference to another workbook, and puts what it returns in the
/// reference's place.
fn for_each_external_reference(
    root: &mut Expr,
    mut replace: impl FnMut(&ExternalWorkbookReference) -> Option<Expr>,
) {
    let mut pending = vec![root];
    while let Some(expr) = pending.pop() {
        if let Expr::ExternalReference(reference) = expr {
            if let Some(replacement) = replace(reference) {
                *expr = replacement;
            }
            continue;
        }
        match expr {
            Expr::Call { args, .. } => pending.extend(args),
            Expr::Invoke { callee, args } => {
                pending.push(callee);
                pending.extend(args);
            }
            Expr::ImplicitIntersection(child)
            | Expr::SpillRef(child)
            | Expr::Unary { operand: child, .. }
            | Expr::Paren(child) => pending.push(child),
            Expr::Binary { left, right, .. }
            | Expr::ReferenceUnion { left, right }
            | Expr::ReferenceIntersection { left, right }
            | Expr::Range {
                start: left,
                end: right,
            } => pending.extend([&mut **left, &mut **right]),
            Expr::Array(rows) => pending.extend(rows.iter_mut().flatten()),
            Expr::Number(_)
            | Expr::Text(_)
            | Expr::Logical(_)
            | Expr::ErrorLit(_)
            | Expr::Ref(_)
            | Expr::StructuredRef(_)
            | Expr::ExternalReference(_)
            | Expr::QualifiedName { .. }
            | Expr::Name(_)
            | Expr::BuiltinCallable(_)
            | Expr::Missing => {}
        }
    }
}

/// Parses a formula of `workbook` for calculation, with its references to linked workbooks whose
/// cells `workbook` stores turned into references to those cells.
pub(super) fn parse_workbook_formula(
    workbook: &WorkbookSnapshot,
    formula: &str,
    limits: CalculationLimits,
) -> Result<ParsedFormula, ParseError> {
    let mut parsed = parse_formula_for_calculation(formula, limits)?;
    let books = workbook.external_books();
    if !books.is_empty() && mentions_linked_workbook(formula) {
        books.bind(parsed.root_mut());
    }
    Ok(parsed)
}

/// Whether `sheet` is the index of a stored sheet of a linked workbook.
pub(super) const fn is_external_sheet(sheet: usize) -> bool {
    sheet >= FIRST_EXTERNAL_SHEET
}
