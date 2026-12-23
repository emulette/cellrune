//! Built-in locale conventions. Calculation follows the [`LocaleProfile`] in its options and never
//! reads the host locale.

/// A locale built into CellRune.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum Locale {
    /// English (United States), the conventions CellRune follows when no profile is supplied.
    #[default]
    EnUs,
    /// Korean (Korea).
    ///
    /// The month, weekday, and `AM`/`PM` names `TEXT` shows and the total label over several
    /// grouping levels are not established, so a formula that needs one is
    /// [`UnsupportedExpression`](crate::CalculationIssueCode::UnsupportedExpression).
    /// A `[$-409]` format section shows the English names.
    KoKr,
}

/// The locale conventions a calculation follows.
///
/// `locale` stands for Excel's regional format: the `DOLLAR` currency symbol, the month, weekday,
/// and `AM`/`PM` names of `TEXT`, the double-byte character rules of `LENB`, `LEFTB`, `RIGHTB`,
/// `MIDB`, `FINDB`, `SEARCHB`, `REPLACEB`, `ASC`, and `DBCS`, and how text reads as a number: the
/// currency symbol it may carry and whether a date may begin with its month (`1/15/2024` reads
/// only under [`Locale::EnUs`]).
/// `display_language` stands for the language of the labels Excel generates, such as the
/// `GROUPBY` and `PIVOTBY` total row; it follows `locale` unless set. Both built-in locales use
/// `.` as the decimal separator and `,` as the thousands separator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct LocaleProfile {
    locale: Locale,
    display_language: Locale,
}

impl LocaleProfile {
    /// Follows `locale` for both the regional format and the generated labels.
    pub const fn new(locale: Locale) -> Self {
        Self {
            locale,
            display_language: locale,
        }
    }

    /// Selects the language of generated labels separately from the regional format, as an Excel
    /// with an English interface and Korean regional settings may show `Total` beside `₩`.
    pub const fn with_display_language(mut self, display_language: Locale) -> Self {
        self.display_language = display_language;
        self
    }

    /// Returns the regional-format locale.
    pub const fn locale(self) -> Locale {
        self.locale
    }

    /// Returns the language of generated labels.
    pub const fn display_language(self) -> Locale {
        self.display_language
    }
}

impl Locale {
    /// The currency symbol `DOLLAR` places before the amount.
    pub(in crate::calculation) const fn currency_symbol(self) -> &'static str {
        match self {
            Self::EnUs => "$",
            Self::KoKr => "₩",
        }
    }

    /// Whether a date written in numbers may begin with its month, as `1/15/2024` does. A date
    /// that begins with a four-digit year reads in every locale.
    pub(in crate::calculation) const fn writes_month_first(self) -> bool {
        match self {
            Self::EnUs => true,
            Self::KoKr => false,
        }
    }

    /// The label of a `GROUPBY` or `PIVOTBY` total.
    pub(in crate::calculation) const fn total_label(self) -> &'static str {
        match self {
            Self::EnUs => "Total",
            Self::KoKr => "합계",
        }
    }

    /// The label of a grand total over several grouping levels, or `None` where it has not been
    /// established.
    pub(in crate::calculation) const fn grand_total_label(self) -> Option<&'static str> {
        match self {
            Self::EnUs => Some("Grand Total"),
            Self::KoKr => None,
        }
    }
}
