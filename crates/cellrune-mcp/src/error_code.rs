//! Stable codes the MCP server reports for its own failures; interop errors keep theirs.

/// A stable dotted error code owned by the MCP server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpCode {
    /// At least one allowed workbook root is required.
    ConfigRootRequired,
    /// Allowed workbook root is not an accessible directory.
    ConfigRootInvalid,
    /// MCP server limit is outside the supported range.
    ConfigLimitInvalid,
    /// Workbook path must be absolute.
    PathAbsoluteRequired,
    /// Workbook path is outside every allowed root.
    PathOutsideRoot,
    /// Workbook path cannot be resolved safely.
    PathInvalid,
    /// Input workbook path is not a regular file.
    PathInputNotFile,
    /// Input workbook exceeds the configured byte limit.
    InputByteLimitExceeded,
    /// Server policy does not allow replacing workbooks.
    OutputOverwriteDisallowed,
    /// Requested write limit exceeds the server's maximum for it.
    OutputWriteLimitAboveMaximum,
    /// Workbook session does not exist.
    SessionNotFound,
    /// Workbook session expired.
    SessionExpired,
    /// Workbook session is busy.
    SessionBusy,
    /// All bounded workbook session slots are busy.
    SessionCacheFull,
    /// Workbook session identifier is exhausted.
    SessionIdExhausted,
    /// Workbook session cache is unavailable.
    SessionUnavailable,
    /// MCP response exceeds the configured byte limit.
    ResponseByteLimitExceeded,
    /// Recalculation was installed, but its delta response exceeds the configured byte limit.
    RecalculationResponseByteLimitExceeded,
    /// MCP response serialization failed.
    ResponseSerializationFailed,
    /// Blocking workbook operation failed.
    WorkerFailed,
    /// MCP resource does not exist.
    ResourceNotFound,
    /// MCP resource cursor is invalid.
    ResourceCursorInvalid,
    /// MCP workbook operation was cancelled.
    OperationCancelled,
}

impl McpCode {
    /// Returns the stable dotted code.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::ConfigRootRequired => "mcp.config.root_required",
            Self::ConfigRootInvalid => "mcp.config.root_invalid",
            Self::ConfigLimitInvalid => "mcp.config.limit_invalid",
            Self::PathAbsoluteRequired => "mcp.path.absolute_required",
            Self::PathOutsideRoot => "mcp.path.outside_root",
            Self::PathInvalid => "mcp.path.invalid",
            Self::PathInputNotFile => "mcp.path.input_not_file",
            Self::InputByteLimitExceeded => "mcp.input.byte_limit_exceeded",
            Self::OutputOverwriteDisallowed => "mcp.output.overwrite_disallowed",
            Self::OutputWriteLimitAboveMaximum => "mcp.output.write_limit_above_maximum",
            Self::SessionNotFound => "mcp.session.not_found",
            Self::SessionExpired => "mcp.session.expired",
            Self::SessionBusy => "mcp.session.busy",
            Self::SessionCacheFull => "mcp.session.cache_full",
            Self::SessionIdExhausted => "mcp.session.id_exhausted",
            Self::SessionUnavailable => "mcp.session.unavailable",
            Self::ResponseByteLimitExceeded => "mcp.response.byte_limit_exceeded",
            Self::RecalculationResponseByteLimitExceeded => {
                "mcp.recalculation.response_byte_limit_exceeded"
            }
            Self::ResponseSerializationFailed => "mcp.response.serialization_failed",
            Self::WorkerFailed => "mcp.worker.failed",
            Self::ResourceNotFound => "mcp.resource.not_found",
            Self::ResourceCursorInvalid => "mcp.resource.cursor_invalid",
            Self::OperationCancelled => "mcp.operation.cancelled",
        }
    }
}
