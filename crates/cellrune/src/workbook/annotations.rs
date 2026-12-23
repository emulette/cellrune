use crate::table::is_xml_10_character;
use crate::{CellAddress, CellRange, ValidationError};

/// Excel's length limits for a hyperlink's texts, in UTF-16 code units; Excel repairs a file
/// holding a longer one by dropping the hyperlink.
const MAX_TARGET: usize = 8_192;
const MAX_LOCATION: usize = 2_084;
const MAX_DISPLAY: usize = 2_084;
const MAX_TOOLTIP: usize = 255;
/// Excel keeps at most this many hyperlinks on a worksheet and repairs a file holding more.
pub(crate) const MAX_SHEET_HYPERLINKS: usize = 65_530;

/// One worksheet hyperlink.
///
/// An external hyperlink names its target through a worksheet relationship; an internal one
/// names a place in this workbook through `location`, which a sheet rename rewrites as it does in
/// the saved part. [`crate::WorkbookChange::SetHyperlink`] sets one built with
/// [`Self::external`] or [`Self::internal`]. A rename leaves a location that does not parse, and
/// the location of an external hyperlink, which points into its target.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hyperlink {
    range: CellRange,
    external: bool,
    target: Option<Box<str>>,
    location: Option<Box<str>>,
    display: Option<Box<str>>,
    tooltip: Option<Box<str>>,
}

impl Hyperlink {
    /// `[display, tooltip]` are the recorded texts; `external` marks a relationship reference,
    /// whose target may not have resolved.
    pub(crate) fn from_xlsx(
        range: CellRange,
        external: bool,
        target: Option<Box<str>>,
        location: Option<Box<str>>,
        [display, tooltip]: [Option<Box<str>>; 2],
    ) -> Self {
        Self {
            range,
            external,
            target,
            location,
            display,
            tooltip,
        }
    }

    /// Creates a hyperlink over `range` that opens `target`, such as a URL, an email address
    /// (`mailto:`), or a file path.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::HyperlinkTextInvalid`] for an empty target or one holding a
    /// character XML 1.0 cannot carry, or [`ValidationError::HyperlinkTextTooLong`] for one longer
    /// than Excel's 8,192 UTF-16 code units.
    pub fn external(range: CellRange, target: impl Into<String>) -> Result<Self, ValidationError> {
        Ok(Self {
            range,
            external: true,
            target: Some(hyperlink_text("target", target.into(), MAX_TARGET)?),
            location: None,
            display: None,
            tooltip: None,
        })
    }

    /// Creates a hyperlink over `range` that opens a place in this workbook: a cell reference
    /// such as `'Sheet 2'!A1`, or a defined name.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::HyperlinkTextInvalid`] for an empty location or one holding a
    /// character XML 1.0 cannot carry, or [`ValidationError::HyperlinkTextTooLong`] for one longer
    /// than Excel's 2,084 UTF-16 code units.
    pub fn internal(
        range: CellRange,
        location: impl Into<String>,
    ) -> Result<Self, ValidationError> {
        Ok(Self {
            range,
            external: false,
            target: None,
            location: Some(hyperlink_text("location", location.into(), MAX_LOCATION)?),
            display: None,
            tooltip: None,
        })
    }

    /// Returns this hyperlink opening `location`, for an external one a place inside its target.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::HyperlinkTextInvalid`] or
    /// [`ValidationError::HyperlinkTextTooLong`] as [`Self::internal`] does.
    pub fn with_location(self, location: impl Into<String>) -> Result<Self, ValidationError> {
        Ok(Self {
            location: Some(hyperlink_text("location", location.into(), MAX_LOCATION)?),
            ..self
        })
    }

    /// Returns this hyperlink recording `display` as its display text. The cell's value is a
    /// separate cell edit.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::HyperlinkTextInvalid`] for empty text or text holding a
    /// character XML 1.0 cannot carry, or [`ValidationError::HyperlinkTextTooLong`] for text
    /// longer than Excel's 2,084 UTF-16 code units.
    pub fn with_display(self, display: impl Into<String>) -> Result<Self, ValidationError> {
        Ok(Self {
            display: Some(hyperlink_text("display", display.into(), MAX_DISPLAY)?),
            ..self
        })
    }

    /// Returns this hyperlink showing `tooltip` as its screen tip.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::HyperlinkTextInvalid`] as [`Self::with_display`] does, or
    /// [`ValidationError::HyperlinkTextTooLong`] for text longer than Excel's 255 UTF-16 code
    /// units.
    pub fn with_tooltip(self, tooltip: impl Into<String>) -> Result<Self, ValidationError> {
        Ok(Self {
            tooltip: Some(hyperlink_text("tooltip", tooltip.into(), MAX_TOOLTIP)?),
            ..self
        })
    }

    /// Returns the cells the hyperlink covers.
    pub const fn range(&self) -> CellRange {
        self.range
    }

    /// Returns the external target, such as a URL or file path, from the worksheet relationship;
    /// `None` for an internal hyperlink or a relationship that does not resolve.
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// Returns the place the hyperlink opens: a cell reference or defined name in this workbook,
    /// or, with a target, a place inside the target document.
    pub fn location(&self) -> Option<&str> {
        self.location.as_deref()
    }

    /// Returns the display text recorded with the hyperlink.
    pub fn display(&self) -> Option<&str> {
        self.display.as_deref()
    }

    /// Returns the screen tip.
    pub fn tooltip(&self) -> Option<&str> {
        self.tooltip.as_deref()
    }

    /// Returns whether the hyperlink references a relationship; its location then points into
    /// the target document, so a sheet rename leaves it alone.
    pub(crate) const fn is_external(&self) -> bool {
        self.external
    }

    pub(crate) fn location_mut(&mut self) -> &mut Option<Box<str>> {
        &mut self.location
    }

    /// Returns this hyperlink over other cells.
    pub(crate) fn with_range(&self, range: CellRange) -> Self {
        Self {
            range,
            ..self.clone()
        }
    }
}

fn hyperlink_text(
    attribute: &'static str,
    text: String,
    limit: usize,
) -> Result<Box<str>, ValidationError> {
    if text.is_empty() || !text.chars().all(is_xml_10_character) {
        return Err(ValidationError::HyperlinkTextInvalid { attribute });
    }
    if text.encode_utf16().count() > limit {
        return Err(ValidationError::HyperlinkTextTooLong { attribute, limit });
    }
    Ok(text.into_boxed_str())
}

/// One cell comment: a legacy note, or the first comment of an Excel 365 comment thread, whose
/// replies follow it. [`crate::WorkbookChange::SetComment`] sets a note built with
/// [`Self::note`]; threads are read only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    address: CellAddress,
    author: Option<Box<str>>,
    text: Box<str>,
    replies: Vec<CommentReply>,
    thread: bool,
}

/// One reply in a comment thread, read-only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentReply {
    author: Option<Box<str>>,
    text: Box<str>,
}

impl CommentReply {
    pub(crate) const fn from_xlsx(author: Option<Box<str>>, text: Box<str>) -> Self {
        Self { author, text }
    }

    /// Returns the author's display name.
    pub fn author(&self) -> Option<&str> {
        self.author.as_deref()
    }

    /// Returns the plain text.
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl Comment {
    pub(crate) const fn from_xlsx(
        address: CellAddress,
        author: Option<Box<str>>,
        text: Box<str>,
    ) -> Self {
        Self {
            address,
            author,
            text,
            replies: Vec::new(),
            thread: false,
        }
    }

    /// Returns this comment as the first comment of a thread, with its replies.
    pub(crate) fn with_replies(mut self, replies: Vec<CommentReply>) -> Self {
        self.replies = replies;
        self.thread = true;
        self
    }

    /// Creates a note on `address` holding the plain text `text`, without an author.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::CommentTextInvalid`] for text holding a character XML 1.0
    /// cannot carry.
    pub fn note(address: CellAddress, text: impl Into<String>) -> Result<Self, ValidationError> {
        let text = text.into();
        if !text.chars().all(is_xml_10_character) {
            return Err(ValidationError::CommentTextInvalid { attribute: "text" });
        }
        Ok(Self::from_xlsx(address, None, text.into_boxed_str()))
    }

    /// Returns this note by `author`.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::CommentTextInvalid`] for an empty author or one holding a
    /// character XML 1.0 cannot carry.
    pub fn with_author(self, author: impl Into<String>) -> Result<Self, ValidationError> {
        let author = author.into();
        if author.is_empty() || !author.chars().all(is_xml_10_character) {
            return Err(ValidationError::CommentTextInvalid {
                attribute: "author",
            });
        }
        Ok(Self {
            author: Some(author.into_boxed_str()),
            ..self
        })
    }

    /// Returns whether this comment starts an Excel 365 thread rather than being a note.
    pub(crate) const fn is_thread(&self) -> bool {
        self.thread
    }

    /// Returns the replies of a comment thread in order; a legacy note has none.
    pub fn replies(&self) -> &[CommentReply] {
        &self.replies
    }

    /// Returns the commented cell.
    pub const fn address(&self) -> CellAddress {
        self.address
    }

    /// Returns the author, `None` when the source names none or an empty one.
    pub fn author(&self) -> Option<&str> {
        self.author.as_deref()
    }

    /// Returns the plain text of every run, without formatting or phonetic runs.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns this comment on another cell.
    pub(crate) fn moved_to(&self, address: CellAddress) -> Self {
        Self {
            address,
            ..self.clone()
        }
    }
}
