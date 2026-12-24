use std::sync::Arc;

use cellrune_binding_support::SharedWorkbookSession;
use cellrune_interop::{
    CalculationOptionsDto, CancellationToken, EditBatchV2Dto, InteropError, ReadLimitOptionsDto,
    RecalculationModeDto, WorkbookSession,
};
use napi::bindgen_prelude::{ToNapiValue, TypeName};
use napi::{Env, Task};

use crate::conversion::{NativeCalculationDelta, NativeCalculationReport};
use crate::error::{catch_panic, napi_error};
use crate::workbook::NativeWorkbook;

pub struct OpenPathTask {
    path: String,
    limits: ReadLimitOptionsDto,
}

impl OpenPathTask {
    pub const fn new(path: String, limits: ReadLimitOptionsDto) -> Self {
        Self { path, limits }
    }
}

impl Task for OpenPathTask {
    type Output = WorkbookSession;
    type JsValue = NativeWorkbook;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        catch_panic(|| {
            WorkbookSession::open_path_with_limits(&self.path, self.limits).map_err(napi_error)
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(NativeWorkbook::new(output))
    }
}

pub struct OpenBytesTask {
    bytes: Vec<u8>,
    limits: ReadLimitOptionsDto,
}

impl OpenBytesTask {
    pub const fn new(bytes: Vec<u8>, limits: ReadLimitOptionsDto) -> Self {
        Self { bytes, limits }
    }
}

impl Task for OpenBytesTask {
    type Output = WorkbookSession;
    type JsValue = NativeWorkbook;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        catch_panic(|| {
            WorkbookSession::open_bytes_with_limits(&self.bytes, self.limits).map_err(napi_error)
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(NativeWorkbook::new(output))
    }
}

type SessionOperation<O> =
    Box<dyn FnOnce(&SharedWorkbookSession) -> Result<O, InteropError> + Send>;

/// Runs one operation that is not cancellable on a worker thread.
pub struct SessionTask<O, J> {
    session: Arc<SharedWorkbookSession>,
    /// Taken by `compute`, which napi calls once.
    operation: Option<SessionOperation<O>>,
    convert: fn(O) -> napi::Result<J>,
}

impl<O, J> SessionTask<O, J> {
    pub(crate) fn new(
        session: Arc<SharedWorkbookSession>,
        operation: impl FnOnce(&SharedWorkbookSession) -> Result<O, InteropError> + Send + 'static,
        convert: fn(O) -> napi::Result<J>,
    ) -> Self {
        Self {
            session,
            operation: Some(Box::new(operation)),
            convert,
        }
    }
}

impl<O: Send + 'static, J: ToNapiValue + TypeName> Task for SessionTask<O, J> {
    type Output = O;
    type JsValue = J;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        catch_panic(|| {
            let operation = self.operation.take().expect("napi computes a task once");
            operation(&self.session).map_err(napi_error)
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        (self.convert)(output)
    }
}

pub struct CalculateTask {
    pub(crate) session: Arc<SharedWorkbookSession>,
    pub(crate) options: CalculationOptionsDto,
    pub(crate) cancellation: CancellationToken,
}

impl Task for CalculateTask {
    type Output = cellrune_interop::CalculationReportDto;
    type JsValue = NativeCalculationReport;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        catch_panic(|| {
            let prepared = {
                self.session
                    .lock()
                    .map_err(napi_error)?
                    .prepare_recalculation_cancellable(
                        RecalculationModeDto::Auto,
                        self.options,
                        self.cancellation.clone(),
                    )
                    .map_err(napi_error)?
            };
            let request_id = prepared.request_id();
            let completed = match prepared.run() {
                Ok(completed) => completed,
                Err(error) => {
                    match self.session.lock() {
                        Ok(mut session) => session.abandon_recalculation(request_id),
                        Err(lifecycle_error) => return Err(napi_error(lifecycle_error)),
                    }
                    return Err(napi_error(error));
                }
            };
            let mut session = self.session.lock().map_err(napi_error)?;
            session
                .install_recalculation(completed)
                .map_err(napi_error)?;
            session.calculation_report().map_err(napi_error)
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(crate::conversion::calculation_report(output))
    }
}

pub struct RecalculateTask {
    pub(crate) session: Arc<SharedWorkbookSession>,
    pub(crate) mode: RecalculationModeDto,
    pub(crate) options: CalculationOptionsDto,
    pub(crate) cancellation: CancellationToken,
}

pub struct PreviewTask {
    pub(crate) session: Arc<SharedWorkbookSession>,
    pub(crate) expected_revision: u64,
    pub(crate) batch: EditBatchV2Dto,
    pub(crate) mode: RecalculationModeDto,
    pub(crate) options: CalculationOptionsDto,
    pub(crate) cancellation: CancellationToken,
}

impl Task for PreviewTask {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        catch_panic(|| {
            let operation = self
                .session
                .cancellable_operation_with(self.cancellation.clone())
                .map_err(napi_error)?;
            let cancellation = operation.token().clone();
            let prepared = {
                self.session
                    .lock()
                    .map_err(napi_error)?
                    .prepare_preview_changes_cancellable(
                        self.expected_revision,
                        self.batch.clone(),
                        self.mode,
                        self.options,
                        &cancellation,
                    )
                    .map_err(napi_error)?
            };
            let request_id = prepared.request_id();
            let completed = match prepared.run() {
                Ok(completed) => completed,
                Err(error) => {
                    match self.session.lock() {
                        Ok(mut session) => session.abandon_recalculation(request_id),
                        Err(lifecycle_error) => return Err(napi_error(lifecycle_error)),
                    }
                    return Err(napi_error(error));
                }
            };
            let serialized = match crate::preview_json::serialize(completed.summary()) {
                Ok(serialized) => serialized,
                Err(error) => {
                    match self.session.lock() {
                        Ok(mut session) => session.abandon_recalculation(request_id),
                        Err(lifecycle_error) => return Err(napi_error(lifecycle_error)),
                    }
                    return Err(error);
                }
            };
            self.session
                .lock()
                .map_err(napi_error)?
                .publish_preview(completed)
                .map_err(napi_error)?;
            drop(operation);
            Ok(serialized)
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(output)
    }
}

impl Task for RecalculateTask {
    type Output = cellrune_interop::CalculationDeltaDto;
    type JsValue = NativeCalculationDelta;

    fn compute(&mut self) -> napi::Result<Self::Output> {
        catch_panic(|| {
            let prepared = {
                self.session
                    .lock()
                    .map_err(napi_error)?
                    .prepare_recalculation_cancellable(
                        self.mode,
                        self.options,
                        self.cancellation.clone(),
                    )
                    .map_err(napi_error)?
            };
            let request_id = prepared.request_id();
            let completed = match prepared.run() {
                Ok(completed) => completed,
                Err(error) => {
                    match self.session.lock() {
                        Ok(mut session) => session.abandon_recalculation(request_id),
                        Err(lifecycle_error) => return Err(napi_error(lifecycle_error)),
                    }
                    return Err(napi_error(error));
                }
            };
            self.session
                .lock()
                .map_err(napi_error)?
                .install_recalculation(completed)
                .map_err(napi_error)
        })
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> napi::Result<Self::JsValue> {
        Ok(crate::conversion::calculation_delta(output))
    }
}
