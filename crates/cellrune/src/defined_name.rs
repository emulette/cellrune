use crate::{FormulaText, SheetId, ValidationError};

/// Visibility scope of a workbook defined name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum DefinedNameScope {
    /// The name is visible throughout the workbook.
    #[default]
    Workbook,
    /// The name is visible only within one sheet.
    Sheet(SheetId),
}

/// A validated workbook or sheet-local name formula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinedName {
    name: Box<str>,
    lookup_key: Box<str>,
    scope: DefinedNameScope,
    formula: FormulaText,
    hidden: bool,
}

impl DefinedName {
    /// Validates a defined name while preserving its raw formula text and scope.
    ///
    /// # Errors
    ///
    /// Returns a [`ValidationError`] when the name is empty, too long, or contains a control
    /// character.
    pub fn new(
        name: impl Into<String>,
        scope: DefinedNameScope,
        formula: FormulaText,
        hidden: bool,
    ) -> Result<Self, ValidationError> {
        let name = name.into();
        if name.is_empty() {
            return Err(ValidationError::DefinedNameEmpty);
        }
        let utf16_len = name.encode_utf16().count();
        if utf16_len > 255 {
            return Err(ValidationError::DefinedNameTooLong { utf16_len });
        }
        if let Some(character) = name.chars().find(|character| character.is_control()) {
            return Err(ValidationError::DefinedNameControlCharacter { character });
        }
        let lookup_key = case_insensitive_key(&name).into_boxed_str();
        Ok(Self {
            name: name.into_boxed_str(),
            lookup_key,
            scope,
            formula,
            hidden,
        })
    }

    /// Checks the name an edit gives against the names Excel accepts (Mac Excel 16.115.2): it
    /// starts with a letter, an underscore, or a backslash; its other ASCII characters are
    /// letters, digits, `.`, `_`, `\\`, or `?`, and it holds no no-break space; and it is no cell
    /// reference in A1 or R1C1 form within the sheet (`R`, `C`, and `RC` included) and no logical
    /// value. A name a formula would read as another expression is refused as well, since
    /// renaming to it would rewrite uses of the old name into that expression. Built-in `_xlnm.`
    /// names are accepted.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::DefinedNameSyntaxInvalid`] for a name these rules refuse.
    pub(crate) fn validate_edit_syntax(&self) -> Result<(), ValidationError> {
        let name = self.name();
        if is_built_in_name(name) {
            return Ok(());
        }
        let invalid = !has_bare_name_characters(name)
            || reads_as_reference_or_logical(name)
            || crate::calculation::formula_references::reads_as_other_than_a_name(name);
        if invalid {
            return Err(ValidationError::DefinedNameSyntaxInvalid {
                name: name.to_owned(),
            });
        }
        Ok(())
    }

    /// Returns the original name spelling.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the workbook or sheet-local visibility scope.
    pub const fn scope(&self) -> DefinedNameScope {
        self.scope
    }

    /// Returns the raw name formula without a leading equals sign.
    pub const fn formula(&self) -> &FormulaText {
        &self.formula
    }

    /// Returns whether the producer hides this name from the normal UI.
    pub const fn hidden(&self) -> bool {
        self.hidden
    }

    pub(crate) fn lookup_key(&self) -> &str {
        &self.lookup_key
    }
}

/// Reports whether `name` is a built-in name, such as `_xlnm.Print_Area`.
pub(crate) fn is_built_in_name(name: &str) -> bool {
    name.get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("_xlnm."))
}

pub(crate) fn case_insensitive_key(value: &str) -> String {
    value.chars().flat_map(char::to_lowercase).collect()
}

/// Whether `name` has the characters Excel lets a defined name, or a sheet name written without
/// quotes, hold (Mac Excel 16.115.2): it starts with a letter, an underscore, or a backslash, and
/// its other ASCII characters are letters, digits, `.`, `_`, `\\`, or `?`, with no no-break space.
/// Other non-ASCII characters are accepted.
pub(crate) fn has_bare_name_characters(name: &str) -> bool {
    let mut characters = name.chars();
    characters
        .next()
        .is_some_and(|first| first.is_alphabetic() || matches!(first, '_' | '\\'))
        && characters.all(|character| {
            character != '\u{a0}'
                && (!character.is_ascii()
                    || character.is_ascii_alphanumeric()
                    || matches!(character, '.' | '_' | '\\' | '?'))
        })
}

/// Whether `name` reads as a cell reference in A1 form or in R1C1 form within the sheet (`R`,
/// `C`, and `RC` included), or as a logical value, in either case.
pub(crate) fn reads_as_reference_or_logical(name: &str) -> bool {
    name.eq_ignore_ascii_case("TRUE")
        || name.eq_ignore_ascii_case("FALSE")
        || crate::CellAddress::from_a1(name).is_ok()
        || is_r1c1_reference_within_sheet(name)
}

/// Whether `value` is an R1C1 reference, `R`, `C`, or `RC` with an optional number after each
/// letter, whose numbers name a row and a column of the sheet.
fn is_r1c1_reference_within_sheet(value: &str) -> bool {
    let upper = value.to_ascii_uppercase();
    let (row, column) = match upper.strip_prefix('R') {
        Some(rest) => match rest.split_once('C') {
            Some((row, column)) => (Some(row), Some(column)),
            None => (Some(rest), None),
        },
        None => match upper.strip_prefix('C') {
            Some(column) => (None, Some(column)),
            None => return false,
        },
    };
    let within = |digits: Option<&str>, maximum: u32| {
        digits.is_none_or(|digits| {
            digits.is_empty()
                || (digits.bytes().all(|byte| byte.is_ascii_digit())
                    && digits
                        .parse::<u32>()
                        .is_ok_and(|number| (1..=maximum).contains(&number)))
        })
    };
    within(row, crate::EXCEL_MAX_ROWS) && within(column, crate::EXCEL_MAX_COLUMNS)
}
