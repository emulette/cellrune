use quick_xml::NsReader;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{QName, ResolveResult};

use super::super::XlsxErrorCode;
use super::super::XlsxReadError;
use super::super::xml::{SPREADSHEETML_STRICT, SPREADSHEETML_TRANSITIONAL, XmlBudget};

const MARKUP_COMPATIBILITY: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const ALTERNATE_CONTENT: &str = "AlternateContent";
const CHOICE: &str = "Choice";
const FALLBACK: &str = "Fallback";
/// The namespaces a `Choice` may require for the reader to select it: the ones it reads, and
/// Markup Compatibility itself, as Excel 16.115.2 selects a `Choice` requiring `mc`.
const UNDERSTOOD_NAMESPACES: [&str; 3] = [
    SPREADSHEETML_TRANSITIONAL,
    SPREADSHEETML_STRICT,
    MARKUP_COMPATIBILITY,
];

/// Selects the content of each Markup Compatibility `mc:AlternateContent` as ECMA-376 Part 3
/// does: the first `mc:Choice` whose `Requires` prefixes all name understood namespaces, else the
/// `mc:Fallback`. The selected branch's children take the place of the `mc:AlternateContent`,
/// and every other branch is skipped. Excel 16.115.2 reads styles this way.
#[derive(Debug, Default)]
pub(super) struct AlternateContentSelector {
    /// Elements open in the source, including skipped and unwrapped ones.
    depth: u64,
    /// The depth of the skipped branch being read.
    skipped: Option<u64>,
    /// Each open `mc:AlternateContent` or selected branch.
    open: Vec<OpenElement>,
}

#[derive(Debug)]
struct OpenElement {
    depth: u64,
    /// For an `mc:AlternateContent`, whether one of its branches was selected; `None` for a
    /// selected branch.
    selected: Option<bool>,
}

impl AlternateContentSelector {
    /// Reports whether the reader processes `event`; an event it does not process is the start or
    /// end of an `mc:AlternateContent` or of its branch, or lies in a branch that is skipped.
    pub(super) fn keeps(
        &mut self,
        event: &Event<'_>,
        reader: &NsReader<&[u8]>,
        budget: &XmlBudget,
    ) -> Result<bool, XlsxReadError> {
        match event {
            Event::Start(element) => {
                self.depth = self.depth.saturating_add(1);
                if self.depth > budget.limits().max_xml_depth() {
                    return Err(budget
                        .error(XlsxErrorCode::XmlDepthExceeded)
                        .with_observed(self.depth));
                }
                Ok(self.skipped.is_none() && self.keeps_element(element, reader, false))
            }
            Event::Empty(element) => {
                Ok(self.skipped.is_none() && self.keeps_element(element, reader, true))
            }
            Event::End(_) => {
                let depth = self.depth;
                self.depth = depth.saturating_sub(1);
                if self.skipped.is_some() {
                    if self.skipped == Some(depth) {
                        self.skipped = None;
                    }
                    return Ok(false);
                }
                if self.open.last().is_some_and(|open| open.depth == depth) {
                    self.open.pop();
                    return Ok(false);
                }
                Ok(true)
            }
            _ => Ok(self.skipped.is_none()),
        }
    }

    fn keeps_element(
        &mut self,
        element: &BytesStart<'_>,
        reader: &NsReader<&[u8]>,
        empty: bool,
    ) -> bool {
        let (namespace, local_name) = reader.resolver().resolve_element(element.name());
        if !matches!(namespace, ResolveResult::Bound(namespace) if namespace.as_ref() == MARKUP_COMPATIBILITY)
        {
            return true;
        }
        let local_name = local_name.as_ref();
        if local_name == ALTERNATE_CONTENT {
            if !empty {
                self.open.push(OpenElement {
                    depth: self.depth,
                    selected: Some(false),
                });
            }
            return false;
        }
        let Some(parent) = self
            .open
            .last_mut()
            .filter(|open| open.depth + 1 == self.depth + u64::from(empty))
        else {
            return true;
        };
        let Some(selected) = parent.selected.as_mut() else {
            return true;
        };
        if !matches!(local_name, CHOICE | FALLBACK) {
            return true;
        }
        if !*selected && (local_name == FALLBACK || requires_understood(element, reader)) {
            *selected = true;
            if !empty {
                self.open.push(OpenElement {
                    depth: self.depth,
                    selected: None,
                });
            }
        } else if !empty {
            self.skipped = Some(self.depth);
        }
        false
    }
}

/// Reports whether every prefix the `Requires` attribute of a `mc:Choice` lists names an
/// understood namespace. A prefix bound to no namespace is not understood.
fn requires_understood(element: &BytesStart<'_>, reader: &NsReader<&[u8]>) -> bool {
    let Some(requires) = element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.as_ref() == "Requires")
    else {
        return false;
    };
    requires.value.split_ascii_whitespace().all(|prefix| {
        let name = format!("{prefix}:_");
        matches!(
            reader.resolver().resolve_element(QName(&name)).0,
            ResolveResult::Bound(namespace)
                if UNDERSTOOD_NAMESPACES
                    .iter()
                    .any(|understood| namespace.as_ref() == *understood)
        )
    })
}
