"use strict";

const native = require("../native.js");
const { inputError, withErrors, withSyncErrors } = require("./errors.js");

function requireOptionalAbortSignal(signal) {
  if (signal !== undefined && !(signal instanceof AbortSignal)) {
    throw inputError("signal must be an AbortSignal");
  }
}

/**
 * Starts a native calculation with a cancellation handle that `signal` aborts and that cancels
 * itself `timeoutMs` milliseconds after the call. An aborted signal or a passed timeout cancels the
 * calculation cooperatively, so the Promise rejects with the calculation's own cancellation error,
 * and a signal aborted before the call cancels it before it calculates.
 */
async function runAbortable(signal, start, timeoutMs) {
  if (signal === undefined && timeoutMs === undefined) {
    return withErrors(withSyncErrors(() => start(null)));
  }
  const cancellation = new native.NativeCancellation(timeoutMs ?? null);
  if (signal === undefined) {
    return withErrors(withSyncErrors(() => start(cancellation)));
  }
  const abort = () => cancellation.cancel();
  if (signal.aborted) {
    abort();
  } else {
    signal.addEventListener("abort", abort, { once: true });
  }
  try {
    return await withErrors(withSyncErrors(() => start(cancellation)));
  } finally {
    signal.removeEventListener("abort", abort);
  }
}

function requireOptionalTimeout(timeoutMs) {
  if (timeoutMs !== undefined && (typeof timeoutMs !== "number" || !Number.isFinite(timeoutMs) || timeoutMs < 0)) {
    throw inputError("timeoutMs must be a non-negative finite number");
  }
}

module.exports = { requireOptionalAbortSignal, requireOptionalTimeout, runAbortable };
