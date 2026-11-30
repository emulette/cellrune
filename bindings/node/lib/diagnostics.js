"use strict";

const { requireObject } = require("./validation.js");

function normalizeDiagnostic(diagnostic) {
  const location = diagnostic.location ?? null;
  return {
    code: diagnostic.code,
    severity: diagnostic.severity,
    message: diagnostic.message,
    location:
      location === null
        ? null
        : {
            source: location.source,
            sheetId: location.sheetId ?? null,
            sheetName: location.sheetName ?? null,
            cell: location.cell ?? null,
            byteOffset: location.byteOffset ?? null,
          },
  };
}

function normalizeDiagnosticPage(value) {
  requireObject(value, "diagnostic page");
  return {
    schemaVersion: value.schemaVersion,
    total: value.total,
    offset: value.offset,
    nextOffset: value.nextOffset ?? null,
    entries: value.entries.map(normalizeDiagnostic),
  };
}

module.exports = {
  normalizeDiagnostic,
  normalizeDiagnosticPage,
};
