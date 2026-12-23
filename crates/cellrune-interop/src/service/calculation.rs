//! Calculation request ownership, cooperative cancellation, and guarded installation.

use cellrune::{CancellationToken, CompletedCalculation, PreparedCalculation};

use super::WorkbookSession;
use super::query::normalized_limit;
use crate::convert::{
    calculation_delta, calculation_delta_cell, calculation_delta_page, calculation_delta_summary,
    calculation_options, calculation_report, count_u64, recalculation_mode,
};
use crate::{
    CalculationDeltaCellPageDto, CalculationDeltaDto, CalculationDeltaPageDto,
    CalculationOptionsDto, CalculationReportDto, INTEROP_SCHEMA_VERSION, InteropError,
    RecalculationModeDto,
};

impl WorkbookSession {
    /// Calculates the current workbook revision and retains the complete result for reads and save.
    ///
    /// # Errors
    ///
    /// Returns a validation error when a deterministic numeric input is not finite.
    pub fn calculate(
        &mut self,
        options: CalculationOptionsDto,
    ) -> Result<CalculationReportDto, InteropError> {
        let prepared = self.prepare_recalculation(RecalculationModeDto::Auto, options)?;
        let request_id = prepared.request_id();
        let completed = match prepared.run() {
            Ok(completed) => completed,
            Err(error) => {
                self.abandon_recalculation(request_id);
                return Err(error);
            }
        };
        self.install_recalculation(completed)?;
        let calculation = self
            .current_calculation()
            .ok_or_else(InteropError::calculation_required)?;
        Ok(calculation_report(self.engine.workbook(), calculation))
    }

    /// Returns counts for the currently installed current-revision calculation.
    ///
    /// # Errors
    ///
    /// Returns a stable state error when the workbook has not been calculated after its latest
    /// edit.
    pub fn calculation_report(&self) -> Result<CalculationReportDto, InteropError> {
        let calculation = self
            .current_calculation()
            .ok_or_else(InteropError::calculation_required)?;
        Ok(calculation_report(self.engine.workbook(), calculation))
    }

    /// Prepares a stateful calculation job that can run without holding the session lock.
    ///
    /// A newer request cooperatively cancels an older active request. Edits may commit while the
    /// returned job runs; installation then rejects a stale revision.
    ///
    /// # Errors
    ///
    /// Returns a stable input or session-state error for invalid deterministic inputs or unsafe
    /// forced incremental calculation.
    pub fn prepare_recalculation(
        &mut self,
        mode: RecalculationModeDto,
        options: CalculationOptionsDto,
    ) -> Result<PreparedRecalculation, InteropError> {
        self.prepare_recalculation_cancellable(mode, options, CancellationToken::new())
    }

    /// Captures a calculation job that `token` also cancels, so a caller can cancel exactly
    /// this request; cancelling the session's active calculation or closing it cancels it too.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::prepare_recalculation`], and `session.cancelled` when the
    /// token is already cancelled; a token cancelled while the job runs makes
    /// [`PreparedRecalculation::run`] fail with `session.cancelled`.
    pub fn prepare_recalculation_cancellable(
        &mut self,
        mode: RecalculationModeDto,
        options: CalculationOptionsDto,
        token: CancellationToken,
    ) -> Result<PreparedRecalculation, InteropError> {
        let options = calculation_options(options)?;
        let request_id = self.next_calculation_id;
        let next_calculation_id = request_id
            .checked_add(1)
            .ok_or_else(InteropError::session_request_id_exhausted)?;
        let prepared =
            self.engine
                .prepare_recalculation(recalculation_mode(mode), options, token.clone())?;
        if let Some((_, active_token)) = &self.active_calculation {
            active_token.cancel();
        }
        self.next_calculation_id = next_calculation_id;
        self.active_calculation = Some((request_id, token));
        Ok(PreparedRecalculation {
            request_id,
            prepared,
        })
    }

    /// Installs a completed calculation if it is still the active current-revision request.
    ///
    /// # Errors
    ///
    /// Returns a stable cancellation or stale-result error without replacing current results.
    pub fn install_recalculation(
        &mut self,
        completed: CompletedRecalculation,
    ) -> Result<CalculationDeltaDto, InteropError> {
        self.require_active_recalculation(completed.request_id)?;
        self.active_calculation = None;
        let delta = self.engine.install(completed.completed)?;
        self.invalidate_preview_for_mutation();
        Ok(calculation_delta(&delta, &|id| {
            self.result_cell_reference(id)
        }))
    }

    /// Calculates and installs a stateful full or incremental result delta.
    ///
    /// # Errors
    ///
    /// Returns a stable input, cancellation, stale, or unsafe-incremental error.
    pub fn recalculate(
        &mut self,
        mode: RecalculationModeDto,
        options: CalculationOptionsDto,
    ) -> Result<CalculationDeltaDto, InteropError> {
        let prepared = self.prepare_recalculation(mode, options)?;
        let request_id = prepared.request_id();
        let completed = match prepared.run() {
            Ok(completed) => completed,
            Err(error) => {
                self.abandon_recalculation(request_id);
                return Err(error);
            }
        };
        self.install_recalculation(completed)
    }

    /// Requests cooperative cancellation of the active calculation.
    pub fn cancel_calculation(&mut self) -> bool {
        let Some((_, token)) = &self.active_calculation else {
            return false;
        };
        token.cancel();
        true
    }

    /// Requests cooperative cancellation only when `request_id` is still the active calculation.
    pub fn cancel_recalculation(&mut self, request_id: u64) -> bool {
        let Some((active_request_id, token)) = &self.active_calculation else {
            return false;
        };
        if *active_request_id != request_id {
            return false;
        }
        token.cancel();
        true
    }

    /// Returns whether a prepared calculation is running or awaiting installation.
    pub const fn calculation_active(&self) -> bool {
        self.active_calculation.is_some()
    }

    /// Clears a failed prepared request without disturbing a newer active request.
    pub fn abandon_recalculation(&mut self, request_id: u64) {
        if self
            .active_calculation
            .as_ref()
            .is_some_and(|(active, _)| *active == request_id)
        {
            self.active_calculation = None;
        }
    }

    /// Returns a cursor page of installed calculation deltas.
    ///
    /// # Errors
    ///
    /// Returns a stable cursor or page-limit error.
    pub fn changes_since(
        &self,
        cursor: u64,
        limit: u32,
    ) -> Result<CalculationDeltaPageDto, InteropError> {
        let page = self.engine.changes_since(cursor, limit as usize)?;
        Ok(calculation_delta_page(&page, &|id| {
            self.result_cell_reference(id)
        }))
    }

    /// Reads one page of the cells of the first installed delta after an exclusive cursor: its
    /// changed cells, then its removed ones. `offset` and `limit` count those cells together, and
    /// `next_cursor` with `next_offset` continue through the delta and into the ones after it.
    ///
    /// [`Self::changes_since`] returns whole deltas; this serves a transport that cannot send one.
    ///
    /// # Errors
    ///
    /// Returns a stable cursor, page-limit, or page-offset error.
    pub fn changed_cells_since(
        &self,
        cursor: u64,
        offset: u64,
        limit: u32,
    ) -> Result<CalculationDeltaCellPageDto, InteropError> {
        let limit = normalized_limit(limit)? as usize;
        let page = self.engine.changes_since(cursor, 1)?;
        let Some(delta) = page.deltas().first() else {
            if offset > 0 {
                return Err(InteropError::page_offset());
            }
            return Ok(CalculationDeltaCellPageDto {
                schema_version: INTEROP_SCHEMA_VERSION,
                requested_cursor: cursor,
                delta: None,
                offset,
                changed_cells: Vec::new(),
                removed_materialized_cells: Vec::new(),
                next_cursor: None,
                next_offset: None,
            });
        };
        let changed = delta.changed_cells();
        let removed = delta.removed_materialized_cells();
        let total = changed.len() + removed.len();
        let start = usize::try_from(offset)
            .ok()
            .filter(|start| *start <= total)
            .ok_or_else(InteropError::page_offset)?;
        let end = start.saturating_add(limit).min(total);
        let reference = |id| self.result_cell_reference(id);
        let changed_cells = changed
            .get(start.min(changed.len())..end.min(changed.len()))
            .unwrap_or_default()
            .iter()
            .map(|change| calculation_delta_cell(change, &reference))
            .collect();
        let removed_materialized_cells = removed
            .get(start.saturating_sub(changed.len())..end.saturating_sub(changed.len()))
            .unwrap_or_default()
            .iter()
            .map(|cell| reference(*cell))
            .collect();
        let (next_cursor, next_offset) = if end < total {
            // The delta's own position rather than the caller's cursor: a zero cursor means the
            // oldest delta still kept, which can be another one by the next call.
            (Some(delta.cursor().saturating_sub(1)), Some(count_u64(end)))
        } else {
            (page.next_cursor(), page.next_cursor().map(|_| 0))
        };
        Ok(CalculationDeltaCellPageDto {
            schema_version: INTEROP_SCHEMA_VERSION,
            requested_cursor: cursor,
            delta: Some(calculation_delta_summary(delta)),
            offset,
            changed_cells,
            removed_materialized_cells,
            next_cursor,
            next_offset,
        })
    }

    pub(super) fn require_active_recalculation(&self, request_id: u64) -> Result<(), InteropError> {
        let active = self
            .active_calculation
            .as_ref()
            .map(|(active_request_id, token)| (*active_request_id, token));
        if active.is_some_and(|(active_request_id, token)| {
            active_request_id == request_id && !token.is_cancelled()
        }) {
            Ok(())
        } else {
            Err(InteropError::calculation_cancelled())
        }
    }
}

/// An interop calculation job that does not borrow or lock its source session while running.
#[derive(Debug)]
pub struct PreparedRecalculation {
    request_id: u64,
    prepared: PreparedCalculation,
}

impl PreparedRecalculation {
    /// Returns the session-local request identifier used for guarded cleanup and installation.
    pub const fn request_id(&self) -> u64 {
        self.request_id
    }

    /// Executes the prepared core calculation.
    ///
    /// # Errors
    ///
    /// Returns a stable cancellation or resource-limit error.
    pub fn run(self) -> Result<CompletedRecalculation, InteropError> {
        Ok(CompletedRecalculation {
            request_id: self.request_id,
            completed: self.prepared.run()?,
        })
    }
}

/// A calculated interop result awaiting current-revision installation.
#[derive(Debug)]
pub struct CompletedRecalculation {
    request_id: u64,
    completed: CompletedCalculation,
}
