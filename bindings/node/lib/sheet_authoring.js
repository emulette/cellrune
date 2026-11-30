"use strict";

const { inputError } = require("./errors.js");
const {
  requireNonNegativeInteger,
  requireOptionalBoolean,
  requireOptionalString,
  requireOptions,
  requireString,
} = require("./validation.js");

const CLEARED_CONTENT = new Set(["contents", "formats", "all"]);
const COLOR_KEYS = ["kind", "argb", "index", "tint"];

function requireKeys(value, allowed, path) {
  for (const key of Object.keys(value)) {
    if (!allowed.includes(key)) {
      throw inputError(`${path}.${key} is not supported`);
    }
  }
}

/** Serializes a line span change: `first`, `last`, and the given extra fields. */
function lines(change, path, kind, extra) {
  requireString(change.sheet, `${path}.sheet`);
  requireNonNegativeInteger(change.first, `${path}.first`);
  requireNonNegativeInteger(change.last, `${path}.last`);
  return { kind, sheet: change.sheet, first: change.first, last: change.last, ...extra };
}

function range(change, path, kind) {
  requireKeys(change, ["kind", "sheet", "range"], path);
  requireString(change.sheet, `${path}.sheet`);
  requireString(change.range, `${path}.range`);
  return { kind, sheet: change.sheet, range: change.range };
}

function outline(change, path, kind) {
  requireKeys(change, ["kind", "sheet", "first", "last", "level", "collapsed"], path);
  requireNonNegativeInteger(change.level, `${path}.level`);
  requireOptionalBoolean(change.collapsed, `${path}.collapsed`);
  return lines(change, path, kind, {
    level: change.level,
    collapsed: change.collapsed === true,
  });
}

function hidden(change, path, kind) {
  requireKeys(change, ["kind", "sheet", "first", "last", "hidden"], path);
  if (typeof change.hidden !== "boolean") {
    throw inputError(`${path}.hidden must be a boolean`);
  }
  return lines(change, path, kind, { hidden: change.hidden });
}

/**
 * Serializes a sheet authoring change: `clearRange`, `mergeCells`, `unmergeCells`,
 * `setRowsHidden`, `setColumnsHidden`, `setRowOutline`, `setColumnOutline`, `setHyperlink`,
 * `clearHyperlinks`, `setComment`, `clearComment`, or `setTabColor`, or returns `undefined` for
 * any other kind.
 */
function serializeSheetChange(change, index) {
  const path = `changes[${index}]`;
  switch (change.kind) {
    case "clearRange":
      requireKeys(change, ["kind", "sheet", "range", "content"], path);
      requireString(change.sheet, `${path}.sheet`);
      requireString(change.range, `${path}.range`);
      if (!CLEARED_CONTENT.has(change.content)) {
        throw inputError(`${path}.content must be "contents", "formats", or "all"`);
      }
      return {
        kind: "clear_range",
        sheet: change.sheet,
        range: change.range,
        content: change.content,
      };
    case "mergeCells":
      return range(change, path, "merge_cells");
    case "unmergeCells":
      return range(change, path, "unmerge_cells");
    case "clearHyperlinks":
      return range(change, path, "clear_hyperlinks");
    case "setRowsHidden":
      return hidden(change, path, "set_rows_hidden");
    case "setColumnsHidden":
      return hidden(change, path, "set_columns_hidden");
    case "setRowOutline":
      return outline(change, path, "set_row_outline");
    case "setColumnOutline":
      return outline(change, path, "set_column_outline");
    case "setHyperlink": {
      requireKeys(
        change,
        ["kind", "sheet", "range", "target", "location", "display", "tooltip"],
        path,
      );
      requireString(change.sheet, `${path}.sheet`);
      requireString(change.range, `${path}.range`);
      const serialized = { kind: "set_hyperlink", sheet: change.sheet, range: change.range };
      for (const key of ["target", "location", "display", "tooltip"]) {
        if (change[key] !== undefined && change[key] !== null) {
          requireOptionalString(change[key], `${path}.${key}`);
          serialized[key] = change[key];
        }
      }
      return serialized;
    }
    case "setComment": {
      requireKeys(change, ["kind", "sheet", "address", "text", "author"], path);
      requireString(change.sheet, `${path}.sheet`);
      requireString(change.address, `${path}.address`);
      requireString(change.text, `${path}.text`);
      const serialized = {
        kind: "set_comment",
        sheet: change.sheet,
        address: change.address,
        text: change.text,
      };
      if (change.author !== undefined && change.author !== null) {
        requireString(change.author, `${path}.author`);
        serialized.author = change.author;
      }
      return serialized;
    }
    case "clearComment":
      requireKeys(change, ["kind", "sheet", "address"], path);
      requireString(change.sheet, `${path}.sheet`);
      requireString(change.address, `${path}.address`);
      return { kind: "clear_comment", sheet: change.sheet, address: change.address };
    case "setTabColor":
      requireKeys(change, ["kind", "sheet", "color"], path);
      requireString(change.sheet, `${path}.sheet`);
      if (change.color !== null) {
        requireOptions(change.color);
        requireKeys(change.color, COLOR_KEYS, `${path}.color`);
      }
      return { kind: "set_tab_color", sheet: change.sheet, color: change.color };
    default:
      return undefined;
  }
}

module.exports = { serializeSheetChange };
