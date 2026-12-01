//! The changes that bring back a sheet's hidden rows and columns, its outlines, its hyperlinks,
//! and its notes.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::WorkbookChange;
use crate::{Column, Outline, Row, Sheet, SheetId, WorkbookDraft};

/// Returns the changes that give sheet `target` of `restored`, `current`, the hidden rows and
/// columns and the outlines `sheet`, sheet `original_id` of `before`, had.
pub(super) fn outline_changes(
    (before, restored): (&WorkbookDraft, &WorkbookDraft),
    (sheet, current): (&Sheet, &Sheet),
    (original_id, target): (SheetId, SheetId),
) -> Vec<WorkbookChange> {
    let mut changes = Vec::new();
    let hidden = |sheet: &Sheet| {
        sheet
            .hidden_rows()
            .iter()
            .map(|row| (row.get(), true))
            .collect::<BTreeMap<_, _>>()
    };
    for (first, last, hidden) in differing_runs(&hidden(sheet), &hidden(current)) {
        if let (Ok(first), Ok(last)) = (Row::new(first), Row::new(last)) {
            changes.push(WorkbookChange::set_rows_hidden(
                target,
                first,
                last,
                hidden.unwrap_or(false),
            ));
        }
    }
    let rows = |draft: &WorkbookDraft, id: SheetId| {
        draft
            .presentation()
            .row_outlines(id)
            .map(|(row, outline)| (row.get(), outline))
            .collect::<BTreeMap<_, _>>()
    };
    for (first, last, outline) in
        differing_runs(&rows(before, original_id), &rows(restored, target))
    {
        if let (Ok(first), Ok(last)) = (Row::new(first), Row::new(last)) {
            changes.push(WorkbookChange::set_row_outline(
                target,
                first,
                last,
                outline.unwrap_or_default(),
            ));
        }
    }
    let columns = |draft: &WorkbookDraft, id: SheetId| {
        draft
            .presentation()
            .column_outlines(id)
            .iter()
            .flat_map(|span| {
                (span.first().get()..=span.last().get())
                    .map(move |column| (column, (span.hidden(), span.outline())))
            })
            .collect::<BTreeMap<_, _>>()
    };
    let (original, now) = (columns(before, original_id), columns(restored, target));
    let flag = |states: &BTreeMap<u32, (bool, Outline)>| {
        states
            .iter()
            .filter(|(_, (hidden, _))| *hidden)
            .map(|(column, _)| (*column, true))
            .collect::<BTreeMap<_, _>>()
    };
    for (first, last, hidden) in differing_runs(&flag(&original), &flag(&now)) {
        if let (Ok(first), Ok(last)) = (Column::new(first), Column::new(last)) {
            changes.push(WorkbookChange::set_columns_hidden(
                target,
                first,
                last,
                hidden.unwrap_or(false),
            ));
        }
    }
    let outlines = |states: &BTreeMap<u32, (bool, Outline)>| {
        states
            .iter()
            .filter(|(_, (_, outline))| *outline != Outline::default())
            .map(|(column, (_, outline))| (*column, *outline))
            .collect::<BTreeMap<_, _>>()
    };
    for (first, last, outline) in differing_runs(&outlines(&original), &outlines(&now)) {
        if let (Ok(first), Ok(last)) = (Column::new(first), Column::new(last)) {
            changes.push(WorkbookChange::set_column_outline(
                target,
                first,
                last,
                outline.unwrap_or_default(),
            ));
        }
    }
    changes.extend(hyperlink_changes(sheet, current, target));
    changes.extend(note_changes(sheet, current, target));
    changes
}

/// Returns the changes that give `current` the notes of `sheet`: a clear of each note it gained
/// on a cell `sheet` had none on, and each note it lost or changed set again. Threaded comments
/// stay as they are.
fn note_changes(sheet: &Sheet, current: &Sheet, target: SheetId) -> Vec<WorkbookChange> {
    fn notes(sheet: &Sheet) -> BTreeMap<crate::CellAddress, &crate::Comment> {
        sheet
            .comments()
            .iter()
            .filter(|comment| !comment.is_thread())
            .map(|comment| (comment.address(), comment))
            .collect()
    }
    let (wanted, now) = (notes(sheet), notes(current));
    let cleared = now
        .keys()
        .filter(|address| !wanted.contains_key(*address))
        .filter(|address| {
            !sheet
                .comments()
                .iter()
                .any(|comment| comment.address() == **address)
        })
        .map(|address| WorkbookChange::clear_comment(target, *address));
    let set = wanted
        .iter()
        .filter(|(address, note)| now.get(*address) != Some(*note))
        .filter(|(address, _)| {
            !current
                .comments()
                .iter()
                .any(|comment| comment.address() == **address && comment.is_thread())
        })
        .map(|(_, note)| WorkbookChange::set_comment(target, (*note).clone()));
    cleared.chain(set).collect()
}

/// Returns the changes that give `current` the hyperlinks of `sheet`: clears of the ranges of
/// those it gained or changed, then the hyperlinks it lost set again. The hyperlinks come back
/// with their own order changed only where they were set again.
fn hyperlink_changes(sheet: &Sheet, current: &Sheet, target: SheetId) -> Vec<WorkbookChange> {
    let (wanted, now) = (
        sheet.hyperlinks().iter().collect::<HashSet<_>>(),
        current.hyperlinks().iter().collect::<HashSet<_>>(),
    );
    let lost = sheet
        .hyperlinks()
        .iter()
        .filter(|hyperlink| !now.contains(hyperlink));
    let gained = current
        .hyperlinks()
        .iter()
        .filter(|hyperlink| !wanted.contains(hyperlink));
    gained
        .map(|hyperlink| WorkbookChange::clear_hyperlinks(target, hyperlink.range()))
        .chain(lost.map(|hyperlink| WorkbookChange::set_hyperlink(target, hyperlink.clone())))
        .collect()
}

/// Returns the runs of consecutive lines whose value in `wanted` differs from `current`, with the
/// value each run takes back, `None` for no entry.
fn differing_runs<T: Copy + PartialEq>(
    wanted: &BTreeMap<u32, T>,
    current: &BTreeMap<u32, T>,
) -> Vec<(u32, u32, Option<T>)> {
    let mut runs = Vec::<(u32, u32, Option<T>)>::new();
    for line in wanted
        .keys()
        .chain(current.keys())
        .copied()
        .collect::<BTreeSet<_>>()
    {
        let value = wanted.get(&line).copied();
        if value == current.get(&line).copied() {
            continue;
        }
        match runs.last_mut() {
            Some((_, last, previous)) if *last + 1 == line && *previous == value => *last = line,
            _ => runs.push((line, line, value)),
        }
    }
    runs
}
