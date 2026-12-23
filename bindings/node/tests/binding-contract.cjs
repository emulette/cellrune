"use strict";

const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { CellRuneError, Workbook, formatDisplayText, functionCatalog } = require("..");

function assertCatalogContract() {
  const catalog = functionCatalog();
  assert.equal(catalog.schemaVersion, 2);
  assert.ok(catalog.entries.length > 0);
  const entries = new Map(catalog.entries.map((entry) => [entry.name, entry]));
  for (const [name, arity] of [
    ["SUM", [1, 255, 1]],
    ["IFS", [2, 254, 2]],
    ["LET", [3, null, 2]],
  ]) {
    const entry = entries.get(name);
    assert.deepEqual(
      [entry.minArguments, entry.maxArguments, entry.argumentStep],
      arity,
      name,
    );
  }
  for (const name of [
    "CODE", "NUMBERVALUE", "DDB", "XNPV",
    "MDETERM", "RANK.AVG", "FORECAST.LINEAR", "FORECAST",
    "NORM.INV", "NORM.S.INV", "NORMINV", "NORMSINV",
    "LOGNORM.DIST", "LOGNORM.INV", "LOGNORMDIST", "LOGINV",
    "PERCENTILE.EXC", "QUARTILE.EXC", "PERCENTRANK.EXC", "STDEVA", "STDEVPA", "VARA", "VARPA",
    "STEYX", "TRIMMEAN", "FISHER", "FISHERINV", "PROB",
    "CHISQ.DIST", "CHISQ.DIST.RT", "CHIDIST", "WEIBULL.DIST", "WEIBULL",
    "CONFIDENCE.NORM", "CONFIDENCE", "CONFIDENCE.T", "IMLOG10", "IMLOG2",
    "BETA.DIST", "BETA.INV", "BETADIST", "BETAINV", "BINOM.DIST", "BINOM.DIST.RANGE",
    "BINOM.INV", "BINOMDIST", "CRITBINOM", "GAMMA", "GAMMA.DIST", "GAMMA.INV",
    "GAMMADIST", "GAMMAINV", "GAMMALN", "GAMMALN.PRECISE", "HYPGEOM.DIST",
    "HYPGEOMDIST", "NEGBINOM.DIST", "NEGBINOMDIST",
    "F.DIST", "F.DIST.RT", "F.INV", "F.INV.RT", "F.TEST", "FDIST", "FINV",
    "FTEST",
    "T.DIST", "T.DIST.2T", "T.DIST.RT", "T.INV", "T.INV.2T", "T.TEST", "TDIST",
    "TINV", "TTEST",
    "Z.TEST", "ZTEST", "COVARIANCE.S",
    "CONVERT", "BESSELI", "BESSELJ", "BESSELK", "BESSELY", "COMPLEX",
    "IMABS", "IMAGINARY", "IMARGUMENT", "IMCONJUGATE", "IMREAL", "IMDIV",
    "IMPOWER", "IMPRODUCT", "IMSUB", "IMSUM", "IMEXP", "IMLN", "IMSQRT",
    "ACCRINT", "ACCRINTM", "COUPDAYBS", "COUPDAYS", "COUPDAYSNC",
    "COUPNCD", "COUPNUM", "COUPPCD", "DISC", "DURATION", "INTRATE",
    "MDURATION", "ODDFPRICE", "ODDFYIELD", "ODDLPRICE", "ODDLYIELD",
    "PRICE", "PRICEDISC", "PRICEMAT", "RECEIVED", "TBILLEQ",
    "TBILLPRICE", "TBILLYIELD", "YIELD", "YIELDDISC", "YIELDMAT",
    "DATEVALUE", "NETWORKDAYS.INTL", "TIMEVALUE", "WORKDAY.INTL",
    "RAND", "RANDBETWEEN", "RANDARRAY", "FIXED",
    "KURT", "SKEW", "SKEW.P",
    "FREQUENCY", "MODE.MULT",
    "CHISQ.TEST", "CHITEST", "CHISQ.INV", "CHISQ.INV.RT", "CHIINV",
    "CUMIPMT", "CUMPRINC", "VDB",
    "IMCOS", "IMCOSH", "IMCOT", "IMCSC", "IMCSCH", "IMSEC", "IMSECH", "IMSIN", "IMSINH", "IMTAN",
    "ENCODEURL", "FILTERXML",
    "CELL",
    "AMORDEGRC", "AMORLINC",
    "BAHTTEXT",
    "ASC", "DBCS", "FINDB", "LEFTB", "LENB", "MIDB", "REPLACEB", "RIGHTB", "SEARCHB", "AGGREGATE",
  ]) {
    assert.ok(entries.has(name), name);
  }
  for (const name of [
    "GROWTH", "LINEST", "LOGEST", "MINVERSE", "MUNIT", "RANDARRAY", "TREND", "XLOOKUP",
    "FREQUENCY", "MODE.MULT",
  ]) {
    assert.equal(entries.get(name).returnsArray, true, name);
  }
  for (const [name, entry] of entries) {
    assert.equal(entry.official, name !== "__XLUDF.DUMMYFUNCTION", name);
  }
}

async function assertIncompleteSaveNamesCells() {
  const workbook = Workbook.create();
  workbook.setFormula("Sheet1", "B2", "=MYSTERY(1)");
  await workbook.calculate();
  await assert.rejects(workbook.toBytes(), (error) => {
    assert.ok(error instanceof CellRuneError);
    assert.equal(error.code, "xlsx.write.incomplete_calculation");
    assert.deepEqual(error.details.cells, [
      { sheetId: 1, sheetName: "Sheet1", address: "B2" },
    ]);
    return true;
  });
}

async function assertDiagnostics() {
  const source = Workbook.create();
  source.setFormula("Sheet1", "A1", "=MYSTERY(1)");
  await source.calculate();
  const reopened = await Workbook.fromBytes(
    await source.toBytes({ invalidateUnavailable: true }),
  );
  assert.deepEqual(reopened.diagnostics(), {
    schemaVersion: 2,
    total: 0,
    offset: 0,
    nextOffset: null,
    entries: [],
  });
  assert.throws(
    () => reopened.diagnostics({ offset: 1 }),
    (error) => error.code === "interop.page.offset_out_of_range",
  );
  await reopened.calculate();
  const temporaryDirectory = fs.mkdtempSync(
    path.join(os.tmpdir(), "cellrune-diagnostics-"),
  );
  const report = await reopened.save(
    path.join(temporaryDirectory, "invalidated.xlsx"),
    { invalidateUnavailable: true },
  );
  fs.rmSync(temporaryDirectory, { force: true, recursive: true });
  assert.equal(report.diagnosticCount, 1);
  assert.equal(report.diagnosticsTruncated, false);
  assert.equal(report.diagnostics.length, 1);
  assert.equal(report.diagnostics[0].code, "xlsx.write.invalidated_result");
  assert.equal(report.diagnostics[0].severity, "warning");
  assert.deepEqual(report.diagnostics[0].location, {
    source: "xl/worksheets/sheet1.xml",
    sheetId: 1,
    sheetName: "Sheet1",
    cell: "A1",
    byteOffset: null,
  });
}

function assertFormulaCheck() {
  const workbook = Workbook.create();
  const revision = workbook.summary().semanticRevision;
  const check = workbook.checkFormula("Sheet1", "=SUM(Sheet1!A1:B2,C3)+MYSTERY()");
  assert.equal(check.parses, true);
  assert.equal(check.parseError, null);
  assert.deepEqual(check.functions, [
    { name: "SUM", supported: true },
    { name: "MYSTERY", supported: false },
  ]);
  assert.deepEqual(check.references, [
    { kind: "area", text: "Sheet1!A1:B2", sheet: "Sheet1", endSheet: null },
    { kind: "area", text: "C3", sheet: "Sheet1", endSheet: null },
  ]);
  const failed = workbook.checkFormula("Sheet1", '="가"+SUM(');
  assert.deepEqual(failed.parseError, {
    code: "formula.parse.unexpected_end",
    message: "unexpected end of formula",
    startUtf16: 9,
    endUtf16: 9,
    limit: null,
  });
  assert.equal(workbook.summary().semanticRevision, revision);
  assert.throws(
    () => workbook.checkFormula("Missing", "=1"),
    (error) => error.code === "interop.sheet.not_found",
  );
}

async function assertFormulaEvaluation() {
  const workbook = Workbook.create();
  workbook.setNumber("Sheet1", "A1", 2);
  workbook.setFormula("Sheet1", "B1", "=A1*2");
  const revision = workbook.summary().semanticRevision;
  assert.deepEqual(await workbook.evaluateFormula("Sheet1", "C1", "=B1+1"), {
    schemaVersion: 2,
    semanticRevision: revision,
    result: { kind: "value", value: { kind: "number", value: 5 } },
    spill: null,
  });
  const spilled = await workbook.evaluateFormula("Sheet1", "D1", "=SEQUENCE(1,2)");
  assert.deepEqual(spilled.spill, {
    range: "D1:E1",
    rows: [[{ kind: "number", value: 1 }, { kind: "number", value: 2 }]],
  });
  const circular = await workbook.evaluateFormula("Sheet1", "C1", "=C1");
  assert.equal(circular.result.code, "calculation.circular_reference");
  assert.equal(workbook.summary().semanticRevision, revision);
  const aborted = new AbortController();
  aborted.abort();
  await assert.rejects(
    workbook.evaluateFormula("Sheet1", "C1", "=B1", { signal: aborted.signal }),
    (error) => error.code === "calculation.target.cancelled",
  );
  await assert.rejects(
    workbook.evaluateFormula("Sheet1", "C1", "B1"),
    (error) => error.code === "validation.user_formula_missing_leading_equals",
  );
}

async function assertIssueCells() {
  const workbook = Workbook.create();
  workbook.setFormula("Sheet1", "A1", "=B1");
  workbook.setFormula("Sheet1", "B1", "=A1");
  workbook.setFormula("Sheet1", "D1", "=MYSTERY()");
  workbook.setFormula("Sheet1", "E1", "=D1*2");
  await workbook.calculate();
  const cells = workbook.readRange("Sheet1", "A1", "E1").cells;
  assert.equal(cells[0].calculated.code, "calculation.circular_reference");
  assert.deepEqual(cells[0].calculated.cycleCells, [
    { sheetId: 1, sheetName: "Sheet1", address: "A1" },
    { sheetId: 1, sheetName: "Sheet1", address: "B1" },
  ]);
  assert.equal("cause" in cells[0].calculated, false);
  assert.equal(cells[4].calculated.code, "calculation.blocked_by_upstream");
  assert.deepEqual(cells[4].calculated.cause, {
    sheetId: 1,
    sheetName: "Sheet1",
    address: "D1",
  });
}

async function assertDisplayText() {
  const workbook = Workbook.create();
  workbook.setNumber("Sheet1", "A1", 1234.5);
  workbook.setFormula("Sheet1", "A2", "=A1*2");
  await workbook.applyChanges(
    workbook.summary().semanticRevision,
    ["A1", "A2"].map((address) => ({
      kind: "setNumberFormat",
      sheet: "Sheet1",
      address,
      id: 164,
      code: "#,##0.00",
      formatKind: "number",
    })),
  );
  await workbook.calculate();
  const full = workbook.readRange("Sheet1", "A1", "A3", { displayText: true });
  assert.deepEqual(
    full.cells.map((cell) => cell.displayText),
    ["1,234.50", "2,469.00", undefined],
  );
  const values = workbook.readRange("Sheet1", "A1", "A2", {
    valuesOnly: true,
    displayText: true,
  });
  assert.equal(values.values[1].displayText, "2,469.00");
  const compact = workbook.readRange("Sheet1", "A1", "A3", { compact: true, displayText: true });
  assert.deepEqual(compact.displayRows, [["1,234.50"], ["2,469.00"], [null]]);
  assert.equal("displayText" in workbook.readRange("Sheet1", "A1", "A1").cells[0], false);
}

async function assertAffectedFormulas() {
  const workbook = Workbook.create();
  workbook.setNumber("Sheet1", "A1", 1);
  workbook.setFormula("Sheet1", "B1", "=A1");
  workbook.setFormula("Sheet1", "C1", "=B1*2");
  await workbook.calculate();
  const page = workbook.affectedFormulas("Sheet1", "A1");
  assert.deepEqual(
    page.entries.map((entry) => entry.cell.address),
    ["B1", "C1"],
  );
  assert.equal(page.unlistedDynamicFormulas, 0);
  assert.equal(
    workbook.affectedFormulas("Sheet1", "A1", { offset: 1 }).entries[0].cell.address,
    "C1",
  );
}

async function assertTimeouts() {
  const workbook = Workbook.create();
  workbook.setFormula("Sheet1", "A1", "=1+1");
  for (const [operation, code] of [
    [() => workbook.calculate({ timeoutMs: 0 }), "session.cancelled"],
    [() => workbook.recalculate({ timeoutMs: 0 }), "session.cancelled"],
    [
      () => workbook.calculateTargets([{ sheet: "Sheet1", start: "A1" }], { timeoutMs: 0 }),
      "calculation.target.cancelled",
    ],
    [
      () => workbook.evaluateFormula("Sheet1", "B1", "=A1", { timeoutMs: 0 }),
      "calculation.target.cancelled",
    ],
    [
      () =>
        workbook.previewChanges(
          workbook.summary().semanticRevision,
          [{ kind: "setFormula", sheet: "Sheet1", address: "A1", formula: "=2" }],
          { timeoutMs: 0 },
        ),
      "session.cancelled",
    ],
    [() => workbook.calculate({ timeoutMs: -1 }), "interop.input.invalid"],
  ]) {
    await assert.rejects(operation(), (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, code);
      return true;
    });
  }
  assert.equal((await workbook.calculate({ timeoutMs: 60_000 })).formulaCount, 1);
}

async function assertEditsSave() {
  const source = Workbook.create();
  source.setNumber("Sheet1", "A1", 2);
  source.setFormula("Sheet1", "B1", "=A1*2");
  source.setFormula("Sheet1", "C1", "=MYSTERY(D1)");
  await source.calculate();
  const workbook = await Workbook.fromBytes(
    await source.toBytes({ invalidateUnavailable: true }),
  );
  const summary = workbook.summary();
  assert.equal(summary.fullCalculationOnLoad, true);
  assert.equal(summary.sheets[0].autoFilter, null);
  assert.equal("autoFilterFilteredColumns" in summary.sheets[0], false);
  assert.equal("hiddenRows" in summary.sheets[0], false);
  workbook.setNumber("Sheet1", "A1", 3);

  const edited = await workbook.editsToBytes();
  const temporaryDirectory = fs.mkdtempSync(
    path.join(os.tmpdir(), "cellrune-binding-"),
  );
  const savedPath = path.join(temporaryDirectory, "edited.xlsx");
  const report = await workbook.saveEdits(savedPath);
  assert.deepEqual(fs.readFileSync(savedPath), edited);
  await assert.rejects(workbook.saveEdits(savedPath), (error) => {
    assert.ok(error instanceof CellRuneError);
    assert.equal(error.code, "xlsx.write.destination_exists");
    return true;
  });
  await workbook.saveEdits(savedPath, { replaceExisting: true });
  fs.rmSync(temporaryDirectory, { force: true, recursive: true });
  assert.deepEqual(report.affectedFormulas, [
    { sheetId: 1, sheetName: "Sheet1", address: "B1" },
  ]);
  assert.equal(report.requestsHostRecalculation, true);
  assert.equal(
    report.outputSha256,
    crypto.createHash("sha256").update(edited).digest("hex"),
  );
  const reopened = await Workbook.fromBytes(edited);
  const cell = reopened.readRange("Sheet1", "A1", "A1").cells[0];
  assert.deepEqual(cell.sourceValue, { kind: "number", value: 3 });
  assert.deepEqual(cell.numberFormat, { id: 0, code: "General", kind: "general" });

  await assert.rejects(Workbook.create().editsToBytes(), (error) => {
    assert.ok(error instanceof CellRuneError);
    assert.equal(error.code, "xlsx.write.invalid_package_plan");
    return true;
  });
}

async function assertWriteLimits() {
  const source = Workbook.create();
  source.setNumber("Sheet1", "A1", 1);
  await source.calculate();
  const bytes = await source.toBytes({ writeLimits: { maxEntries: 64 } });
  for (const [writeLimits, code] of [
    [{ maxEntries: 1 }, "xlsx.write.resource_limit_exceeded"],
    [{ maxEntries: 0 }, "interop.limit.invalid"],
    [{ max_entries: 64 }, "interop.limit.payload_invalid"],
    [{ maxEntrys: 64 }, "interop.limit.payload_invalid"],
  ]) {
    await assert.rejects(source.toBytes({ writeLimits }), (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, code, JSON.stringify(writeLimits));
      return true;
    });
  }
  const edited = await Workbook.fromBytes(bytes);
  edited.setNumber("Sheet1", "A1", 2);
  await edited.editsToBytes({ writeLimits: { maxEditedCells: 1 } });
  await assert.rejects(
    edited.editsToBytes({ writeLimits: { maxEntries: 1 } }),
    (error) => error.code === "xlsx.write.resource_limit_exceeded",
  );
}

async function assertLimits() {
  const workbook = Workbook.create();
  workbook.setFormula("Sheet1", "A1", "=SUM(B1:B200)");
  const limited = await workbook.calculate({
    calculationLimits: { maxArrayCells: 100 },
  });
  assert.equal(limited.unavailableCount, 1);
  assert.equal((await workbook.calculate()).unavailableCount, 0);
  for (const [limits, code] of [
    [{ maxArayCells: 100 }, "interop.limit.payload_invalid"],
    [{ maxArrayCells: -1 }, "interop.limit.payload_invalid"],
    [{ maxArrayCells: 100n }, "interop.limit.payload_invalid"],
    [{ maxArrayCells: Number.NaN }, "interop.limit.payload_invalid"],
    [{ maxArrayCells: Number.POSITIVE_INFINITY }, "interop.limit.payload_invalid"],
    [{ max_array_cells: 100 }, "interop.limit.payload_invalid"],
    [[100], "interop.limit.payload_invalid"],
    ["100", "interop.limit.payload_invalid"],
    [new Map([["maxArrayCells", 100]]), "interop.limit.payload_invalid"],
    [new Date(0), "interop.limit.payload_invalid"],
    [new (class Limits { maxArrayCells = 100; })(), "interop.limit.payload_invalid"],
    [{ maxArrayCells: 0 }, "interop.limit.invalid"],
  ]) {
    await assert.rejects(workbook.calculate({ calculationLimits: limits }), (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, code);
      assert.equal(error.kind, "input");
      return true;
    });
  }
  const revision = workbook.summary().semanticRevision;
  const changes = [
    { kind: "setValue", sheet: "Sheet1", address: "B1", value: { kind: "number", value: 1 } },
  ];
  const preview = await workbook.previewChanges(revision, changes, {
    calculationLimits: { maxArrayCells: 1000 },
  });
  assert.equal(preview.report.calculationOptions.limits.maxArrayCells, 1000);
  workbook.discardPreview(preview.previewId);
  for (const [limits, code] of [
    [{ maxArayCells: 100 }, "interop.limit.payload_invalid"],
    [{ maxArrayCells: -1 }, "interop.limit.payload_invalid"],
    [{ max_array_cells: 100 }, "interop.limit.payload_invalid"],
    [[100], "interop.limit.payload_invalid"],
    [{ maxArrayCells: 0 }, "interop.limit.invalid"],
  ]) {
    await assert.rejects(
      workbook.previewChanges(revision, changes, { calculationLimits: limits }),
      (error) => {
        assert.ok(error instanceof CellRuneError);
        assert.equal(error.code, code, JSON.stringify(limits));
        return true;
      },
    );
  }

  const source = Workbook.create();
  source.setNumber("Sheet1", "A1", 1);
  await source.calculate();
  const bytes = await source.toBytes();
  await assert.rejects(
    Workbook.fromBytes(bytes, { readLimits: { maxEntryUncompressedBytes: 64 } }),
    (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, "xlsx.entry_too_large");
      return true;
    },
  );
  for (const readLimits of [
    { maxEntries: 100n },
    { max_entries: 1 },
    [1],
    new Map([["maxEntries", 1]]),
  ]) {
    await assert.rejects(Workbook.fromBytes(bytes, { readLimits }), (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, "interop.limit.payload_invalid");
      return true;
    });
  }
  await Workbook.fromBytes(bytes, {
    readLimits: { maxEntryUncompressedBytes: 1 << 20 },
  });
}

async function assertExactNumbers() {
  // Both have 17 significant digits; a JSON parser without correct rounding reads them one
  // ULP away.
  const serial = 45158.311281307004;
  const number = 1234.5678901234567;
  const workbook = Workbook.create();
  workbook.setFormula("Sheet1", "A1", "=NOW()");
  workbook.setFormula("Sheet1", "A2", "=TODAY()");
  const read = () =>
    workbook.readRange("Sheet1", "A1", "A2").cells.map((cell) => cell.calculated.value.value);
  const targeted = await workbook.calculateTargets(
    [{ sheet: "Sheet1", start: "A1", end: "A2" }],
    { nowSerial: serial, todaySerial: serial },
  );
  assert.deepEqual(targeted.cells.map((cell) => cell.result.value.value), [serial, serial]);
  await workbook.calculate({ nowSerial: serial, todaySerial: serial });
  assert.deepEqual(read(), [serial, serial]);
  await workbook.recalculate({ mode: "full", nowSerial: serial, todaySerial: serial });
  assert.deepEqual(read(), [serial, serial]);

  const setNumber = (address) => [
    { kind: "setValue", sheet: "Sheet1", address, value: { kind: "number", value: number } },
  ];
  const preview = await workbook.previewChanges(
    workbook.summary().semanticRevision,
    setNumber("B1"),
    { mode: "full", nowSerial: serial, todaySerial: serial },
  );
  assert.equal(preview.report.calculationOptions.nowSerial, serial);
  await workbook.commitPreview(preview.previewId);
  assert.deepEqual(read(), [serial, serial]);
  await workbook.applyChanges(workbook.summary().semanticRevision, setNumber("B2"));
  await workbook.applyChangesV2(workbook.summary().semanticRevision, setNumber("B3"));
  assert.deepEqual(
    workbook.readRange("Sheet1", "B1", "B3").cells.map((cell) => cell.sourceValue.value),
    [number, number, number],
  );
}

async function assertRandomSeed() {
  const workbook = Workbook.create();
  workbook.setFormula("Sheet1", "A1", "=RAND()");
  workbook.setFormula("Sheet1", "A2", "=RANDBETWEEN(1,1000000)");
  const results = () =>
    workbook.readRange("Sheet1", "A1", "A2").cells.map((cell) => cell.calculated);
  const numbers = () => results().map((result) => result.value.value);

  assert.equal((await workbook.calculate()).unavailableCount, 2);
  assert.deepEqual(
    results().map((result) => result.code),
    ["calculation.volatile_input_missing", "calculation.volatile_input_missing"],
  );
  assert.equal((await workbook.calculate({ randomSeed: 7 })).unavailableCount, 0);
  const first = numbers();
  assert.ok(first[0] >= 0 && first[0] < 1 && first[1] >= 1 && first[1] <= 1_000_000);
  await workbook.recalculate({ mode: "full", randomSeed: 7 });
  assert.deepEqual(numbers(), first);
  const targeted = await workbook.calculateTargets(
    [{ sheet: "Sheet1", start: "A1", end: "A2" }],
    { randomSeed: 7 },
  );
  assert.deepEqual(
    targeted.cells.map((cell) => cell.result.value.value),
    first,
  );
  await workbook.calculate({ randomSeed: 8 });
  assert.notDeepEqual(numbers(), first);

  const preview = await workbook.previewChanges(
    workbook.summary().semanticRevision,
    [{ kind: "setValue", sheet: "Sheet1", address: "B1", value: { kind: "number", value: 1 } }],
    { randomSeed: 7 },
  );
  assert.equal(preview.report.calculationOptions.randomSeed, 7);
  workbook.discardPreview(preview.previewId);
  for (const invalid of [-1, 1.5, 2 ** 32, Number.NaN, 7n, "7", true]) {
    for (const operation of [
      () => workbook.calculate({ randomSeed: invalid }),
      () => workbook.recalculate({ randomSeed: invalid }),
      () => workbook.calculateTargets([{ sheet: "Sheet1", start: "A1" }], { randomSeed: invalid }),
      () => workbook.previewChanges(
        0n,
        [{ kind: "setValue", sheet: "Sheet1", address: "B1", value: { kind: "number", value: 1 } }],
        { randomSeed: invalid },
      ),
    ]) {
      await assert.rejects(operation(), (error) => {
        assert.ok(error instanceof CellRuneError);
        assert.equal(error.code, "interop.input.invalid");
        assert.equal(error.kind, "input");
        return true;
      });
    }
  }
}

async function assertLocaleProfile() {
  const workbook = Workbook.create();
  workbook.setFormula("Sheet1", "A1", "=DOLLAR(1234.567,2)");
  workbook.setFormula("Sheet1", "A2", "=LENB(\"가나\")");
  const values = () =>
    workbook.readRange("Sheet1", "A1", "A2").cells.map((cell) => cell.calculated.value.value);
  const korean = { locale: "ko-KR" };

  await workbook.calculate();
  assert.deepEqual(values(), ["$1,234.57", 2]);
  await workbook.calculate({ localeProfile: korean });
  assert.deepEqual(values(), ["₩1,234.57", 4]);
  await workbook.recalculate({ mode: "full" });
  assert.deepEqual(values(), ["$1,234.57", 2]);
  await workbook.recalculate({ mode: "full", localeProfile: korean });
  assert.deepEqual(values(), ["₩1,234.57", 4]);
  const targeted = await workbook.calculateTargets(
    [{ sheet: "Sheet1", start: "A1" }],
    { localeProfile: korean },
  );
  assert.equal(targeted.cells[0].result.value.value, "₩1,234.57");
  const preview = await workbook.previewChanges(
    workbook.summary().semanticRevision,
    [{ kind: "setValue", sheet: "Sheet1", address: "B1", value: { kind: "number", value: 1 } }],
    { localeProfile: { locale: "ko-KR", displayLanguage: "en-US" } },
  );
  assert.deepEqual(preview.report.calculationOptions.localeProfile, {
    locale: "ko-KR",
    displayLanguage: "en-US",
  });
  workbook.discardPreview(preview.previewId);
  const defaultPreview = await workbook.previewChanges(
    workbook.summary().semanticRevision,
    [{ kind: "setValue", sheet: "Sheet1", address: "B1", value: { kind: "number", value: 1 } }],
  );
  assert.equal("localeProfile" in defaultPreview.report.calculationOptions, false);
  workbook.discardPreview(defaultPreview.previewId);

  for (const invalid of ["ko-KR", null, [], { locale: 1 }, { locale: "ko-KR", region: "KR" }, {}]) {
    await assert.rejects(workbook.calculate({ localeProfile: invalid }), (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, "interop.input.invalid");
      return true;
    });
  }
  for (const invalid of [{ locale: "ja-JP" }, { locale: "ko-KR", displayLanguage: "ko" }]) {
    for (const operation of [
      () => workbook.calculate({ localeProfile: invalid }),
      () => workbook.recalculate({ localeProfile: invalid }),
    ]) {
      await assert.rejects(operation(), (error) => {
        assert.ok(error instanceof CellRuneError);
        assert.equal(error.code, "interop.calculation.locale_profile_invalid");
        assert.equal(error.kind, "input");
        return true;
      });
    }
  }
}

function assertDisplayFormat() {
  assert.equal(formatDisplayText({ kind: "number", value: 1234.567 }, "#,##0.00"), "1,234.57");
  assert.equal(
    formatDisplayText({ kind: "number", value: 0 }, "yyyy-mm-dd", { dateSystem: "excel_1904" }),
    "1904-01-01",
  );
  assert.equal(formatDisplayText({ kind: "text", value: "abc" }, "\"name: \"@"), "name: abc");
  assert.equal(formatDisplayText({ kind: "logical", value: true }, "0"), "TRUE");
  for (const [operation, code] of [
    [
      () => formatDisplayText({ kind: "number", value: 5 }, "*-0"),
      "display_format.unsupported",
    ],
    [
      () => formatDisplayText({ kind: "number", value: 1 }, "0", { dateSystem: "excel_1901" }),
      "interop.display_format.request_invalid",
    ],
    [() => formatDisplayText(1, "0"), "interop.input.invalid"],
    [() => formatDisplayText({ kind: "number", value: 1 }, "0", { width: 9 }), "interop.input.invalid"],
  ]) {
    assert.throws(operation, (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, code);
      assert.equal(error.kind, "input");
      return true;
    });
  }
}

async function assertVolatileInputRecalculation() {
  const workbook = Workbook.create();
  workbook.setNumber("Sheet1", "A1", 1);
  workbook.setFormula("Sheet1", "B1", "=TODAY()");
  workbook.setFormula("Sheet1", "C1", "=RAND()+B1");
  workbook.setFormula("Sheet1", "D1", "=A1+1");
  const initial = await workbook.recalculate({ todaySerial: 45000, randomSeed: 1 });
  assert.equal(initial.mode, "full");
  for (const [randomSeed, changed] of [[1, ["B1", "C1"]], [2, ["C1"]]]) {
    const delta = await workbook.recalculate({ todaySerial: 45001, randomSeed });
    assert.equal(delta.mode, "incremental");
    assert.equal(delta.reason, "dirty_subset");
    assert.equal(delta.evaluatedCount, changed.length);
    assert.deepEqual(delta.changedCells.map((cell) => cell.cell.address), changed);
  }
  const forced = await workbook.recalculate({
    mode: "incremental",
    todaySerial: 45001,
    randomSeed: 3,
  });
  assert.equal(forced.reason, "incremental_requested");
  assert.equal(forced.evaluatedCount, 1);
  const full = await workbook.recalculate({
    todaySerial: 45001,
    randomSeed: 3,
    arithmeticSemantics: "ieee_754",
  });
  assert.equal(full.mode, "full");
  assert.equal(full.reason, "options_changed");
}

async function assertCapabilityScan() {
  const workbook = Workbook.create();
  workbook.setFormula("Sheet1", "A1", "=SUM(1,2)");
  workbook.setFormula("Sheet1", "A2", "=MYSTERY(1)");
  workbook.setFormula("Sheet1", "A3", "=TODAY()");
  const page = await workbook.scanCapabilities({ limit: 2 });
  assert.deepEqual([page.formulaCount, page.supportedCount], [3, 2]);
  assert.deepEqual(
    page.entries.map((entry) => entry.cell.address),
    ["A1", "A2"],
  );
  assert.deepEqual(page.entries[1].issueCodes, [
    "calculation.unsupported_function",
  ]);
  assert.equal(page.nextOffset, 2);
  const rest = await workbook.scanCapabilities({ offset: 2, todaySerial: 45000 });
  assert.equal(rest.supportedCount, 2);
  assert.equal(rest.entries[0].supported, true);
  assert.equal(rest.nextOffset, null);
}

async function assertDeleteSheet() {
  const workbook = Workbook.create();
  workbook.addSheet("Data");
  workbook.setNumber("Data", "A1", 2);
  workbook.setFormula("Data", "B1", "=A1*10");
  workbook.setFormula("Sheet1", "A1", "=Data!A1+1");
  await workbook.calculate();

  workbook.deleteSheet("data");
  assert.deepEqual(
    workbook.summary().sheets.map((sheet) => sheet.name),
    ["Sheet1"],
  );
  assert.equal(
    workbook.readRange("Sheet1", "A1", "A1").cells[0].formula,
    "=#REF!+1",
  );
  const delta = await workbook.recalculate();
  // The deletion leaves every formula of the workbook to calculate again.
  assert.deepEqual(
    [delta.mode, delta.reason],
    ["full", "dirty_set_covers_workbook"],
  );
  assert.deepEqual(delta.removedMaterializedCells, [
    { sheetId: 2, sheetName: "Data", address: "B1" },
  ]);

  const receipt = await workbook.applyChanges(workbook.summary().semanticRevision, [
    { kind: "addSheet", name: "Data" },
    { kind: "deleteSheet", sheet: "Data" },
  ]);
  assert.deepEqual(receipt.createdSheetIds, [3]);
  assert.equal(receipt.topologyChanged, true);
  assert.throws(
    () => workbook.deleteSheet("Sheet1"),
    (error) =>
      error instanceof CellRuneError &&
      error.code === "validation.last_visible_sheet" &&
      error.kind === "validation",
  );
  assert.throws(
    () => workbook.deleteSheet("Data"),
    (error) => error.code === "interop.sheet.not_found",
  );
}

async function assertImportSheet() {
  const source = Workbook.create();
  const target = Workbook.create();
  source.setNumber("Sheet1", "A1", 3);
  source.setFormula("Sheet1", "B1", "=Sheet1!A1*2");
  const receipt = await target.importSheet(
    target.summary().semanticRevision,
    source,
    "sheet1",
    1,
  );
  assert.deepEqual(receipt.createdSheetIds, [2]);
  assert.notEqual(receipt.inverse, null);
  assert.deepEqual(
    target.summary().sheets.map((sheet) => sheet.name),
    ["Sheet1", "Sheet1 (2)"],
  );
  assert.equal(
    target.readRange("Sheet1 (2)", "B1", "B1").cells[0].formula,
    "='Sheet1 (2)'!A1*2",
  );
  // A workbook can import from itself.
  const own = await target.importSheet(
    target.summary().semanticRevision,
    target,
    "Sheet1",
    0,
  );
  assert.deepEqual(own.createdSheetIds, [3]);
  source.setFormula("Sheet1", "C1", "=Sheet9!A1");
  await assert.rejects(
    () =>
      target.importSheet(target.summary().semanticRevision, source, "Sheet1", 0),
    validationError("validation.sheet_import_unsupported"),
  );
  await assert.rejects(
    () => target.importSheet(target.summary().semanticRevision, {}, "Sheet1", 0),
    (error) => error.code === "interop.input.invalid",
  );
}

function validationError(code) {
  return (error) =>
    error instanceof CellRuneError &&
    error.code === code &&
    error.kind === "validation";
}

async function assertSheetStructureChanges() {
  const workbook = Workbook.create();
  workbook.addSheet("Data");
  workbook.setNumber("Data", "A1", 2);
  workbook.setFormula("Data", "B1", "=Data!A1*10");
  await workbook.applyChanges(workbook.summary().semanticRevision, [
    { kind: "setDefinedName", name: "Rate", formula: "=Data!$A$1", hidden: false },
    { kind: "setFormula", sheet: "Sheet1", address: "A1", formula: "=Rate*2" },
  ]);

  const receipt = await workbook.applyChanges(workbook.summary().semanticRevision, [
    { kind: "copySheet", sheet: "data", position: 1 },
    {
      kind: "setValue",
      sheet: "Data (2)",
      address: "A1",
      value: { kind: "number", value: 7 },
    },
    { kind: "moveSheet", sheet: "Data", position: 0 },
    { kind: "renameDefinedName", name: "rate", newName: "Price" },
    { kind: "setSheetAutoFilter", sheet: "Sheet1", range: "A1:C9" },
  ]);
  assert.deepEqual(receipt.createdSheetIds, [3]);
  assert.equal(receipt.topologyChanged, true);
  let summary = workbook.summary();
  assert.deepEqual(
    summary.sheets.map((sheet) => [sheet.id, sheet.name]),
    [
      [2, "Data"],
      [1, "Sheet1"],
      [3, "Data (2)"],
    ],
  );
  assert.equal(summary.sheets[1].autoFilter, "A1:C9");
  const copied = workbook.readRange("Data (2)", "A1", "B1").cells;
  assert.deepEqual(copied[0].sourceValue, { kind: "number", value: 7 });
  assert.equal(copied[1].formula, "='Data (2)'!A1*10");
  assert.equal(
    workbook.readRange("Sheet1", "A1", "A1").cells[0].formula,
    "=Price*2",
  );

  await workbook.applyChanges(workbook.summary().semanticRevision, [
    { kind: "setSheetAutoFilter", sheet: "Sheet1" },
  ]);
  assert.equal(workbook.summary().sheets[1].autoFilter, null);
  const revision = workbook.summary().semanticRevision;
  await assert.rejects(
    () =>
      workbook.applyChanges(revision, [
        { kind: "moveSheet", sheet: "Data", position: 3 },
      ]),
    validationError("validation.sheet_position_out_of_range"),
  );
  await assert.rejects(
    () =>
      workbook.applyChanges(revision, [
        { kind: "renameDefinedName", name: "Rate", newName: "Other" },
      ]),
    validationError("validation.unknown_defined_name"),
  );
  await assert.rejects(
    () =>
      workbook.applyChanges(revision, [
        { kind: "copySheet", sheet: "Data", position: -1 },
      ]),
    (error) => error.code === "interop.input.invalid",
  );

  for (const [address, text] of [
    ["F1", "Item"],
    ["G1", "Amount"],
    ["F2", "Pen"],
    ["F3", "Ink"],
  ]) {
    workbook.setText("Sheet1", address, text);
  }
  workbook.setNumber("Sheet1", "G2", 2);
  workbook.setNumber("Sheet1", "G3", 3);
  await assert.rejects(
    () =>
      workbook.applyChangesV2(workbook.summary().semanticRevision, [
        { kind: "createTable", sheet: "Sheet1", range: "F1:G1" },
      ]),
    validationError("validation.table_range_invalid"),
  );
  const created = await workbook.applyChangesV2(workbook.summary().semanticRevision, [
    { kind: "createTable", sheet: "sheet1", range: "F1:G2" },
    { kind: "setTableRange", tableId: 1, range: "F1:G3" },
  ]);
  assert.deepEqual(created.changedTableIds, [1]);
  summary = workbook.summary();
  const table = summary.sheets[1].tables[0];
  assert.deepEqual(
    [table.id, table.displayName, table.range],
    [1, "Table1", "F1:G3"],
  );
  await workbook.applyChangesV2(workbook.summary().semanticRevision, [
    { kind: "convertTableToRange", tableId: 1 },
  ]);
  assert.deepEqual(workbook.summary().sheets[1].tables, []);
  workbook.close();
}

const SHEET_METADATA_FIXTURE = path.join(
  __dirname,
  "..",
  "..",
  "..",
  "binding-contract",
  "sheet-metadata.xlsx",
);

const SURFACE_AUTHORING_FIXTURE = path.join(
  __dirname,
  "..",
  "..",
  "..",
  "binding-contract",
  "surface-authoring.xlsx",
);

async function assertGridEdits() {
  const workbook = Workbook.create();
  for (let row = 1; row <= 5; row += 1) {
    workbook.setNumber("Sheet1", `A${row}`, row);
  }
  workbook.setFormula("Sheet1", "B1", "=SUM(A1:A5)");
  workbook.setFormula("Sheet1", "B2", "=A3*10");
  const formula = (address) =>
    workbook.readRange("Sheet1", address, address).cells[0].formula;

  const receipt = await workbook.applyChanges(workbook.summary().semanticRevision, [
    { kind: "insertRows", sheet: "sheet1", row: 2, count: 2 },
  ]);
  assert.equal(receipt.topologyChanged, true);
  assert.deepEqual([formula("B1"), formula("B4")], ["=SUM(A1:A7)", "=A5*10"]);
  assert.deepEqual(receipt.inverse, {
    changes: [{ kind: "deleteRows", sheet: "Sheet1", first: 2, last: 3 }],
    unrestored: [],
  });
  await workbook.applyChangesV2(
    workbook.summary().semanticRevision,
    receipt.inverse.changes,
  );
  assert.deepEqual([formula("B1"), formula("B2")], ["=SUM(A1:A5)", "=A3*10"]);

  // A previewed batch carries the same inverse in its report and in the committed receipt.
  const preview = await workbook.previewChanges(workbook.summary().semanticRevision, [
    { kind: "insertRows", sheet: "Sheet1", row: 2, count: 1 },
  ]);
  const previewInverse = {
    changes: [{ kind: "deleteRows", sheet: "Sheet1", first: 2, last: 2 }],
    unrestored: [],
  };
  assert.deepEqual(preview.report.editReceipt.inverse, previewInverse);
  const committed = await workbook.commitPreview(preview.previewId);
  assert.deepEqual(committed.edit.inverse, previewInverse);
  await workbook.applyChangesV2(
    workbook.summary().semanticRevision,
    committed.edit.inverse.changes,
  );
  assert.deepEqual([formula("B1"), formula("B2")], ["=SUM(A1:A5)", "=A3*10"]);

  const copied = await workbook.applyChanges(workbook.summary().semanticRevision, [
    { kind: "copyRange", sheet: "Sheet1", source: "B2", destination: "C2:C3" },
    {
      kind: "moveColumns",
      sheet: "Sheet1",
      first: 3,
      last: 3,
      destination: 5,
    },
    { kind: "moveRows", sheet: "Sheet1", first: 5, last: 5, destination: 1 },
    { kind: "moveRange", sheet: "Sheet1", source: "A2", destination: "G9" },
  ]);
  assert.ok(copied.inverse);
  await workbook.applyChangesV2(
    workbook.summary().semanticRevision,
    copied.inverse.changes,
  );
  assert.deepEqual([formula("B1"), formula("B2")], ["=SUM(A1:A5)", "=A3*10"]);
  assert.equal(
    (await workbook.applyChanges(workbook.summary().semanticRevision, [
      { kind: "setValue", sheet: "Sheet1", address: "Z1", value: { kind: "number", value: 1 } },
    ])).inverse,
    undefined,
  );
  // Pasting over A3 leaves the formula that read it a #REF!, as Excel does.
  await workbook.applyChanges(workbook.summary().semanticRevision, [
    { kind: "moveRange", sheet: "Sheet1", source: "D1", destination: "A3" },
  ]);
  assert.deepEqual([formula("B1"), formula("B2")], ["=SUM(A1:A5)", "=#REF!*10"]);
  await assert.rejects(
    () =>
      workbook.applyChangesV2(workbook.summary().semanticRevision, [
        { kind: "insertRows", sheet: "Sheet1", row: 1, count: 1, extra: 1 },
      ]),
    (error) => error instanceof CellRuneError && error.code === "interop.input.invalid",
  );
  for (const apply of ["applyChanges", "applyChangesV2"]) {
    await assert.rejects(
      () =>
        workbook[apply](workbook.summary().semanticRevision, [
          { kind: "addSheet", name: "Other" },
          { kind: "deleteSheet", sheet: "Other", extra: 1 },
        ]),
      (error) => error.details.detail === "changes[1].extra is not supported",
    );
  }
}

async function assertSurfaceAuthoring() {
  const bytes = fs.readFileSync(SURFACE_AUTHORING_FIXTURE);
  const workbook = await Workbook.fromBytes(bytes);
  const [data, filtered] = workbook.summary().sheets;
  assert.deepEqual(data.frozenPane, { rows: 1, columns: 0 });
  assert.equal("frozenPane" in filtered, false);
  const phonetics = workbook.phonetics("data");
  assert.equal(phonetics.total, 1);
  assert.deepEqual(phonetics.entries[0], {
    address: "D2",
    runs: [
      { startUtf16: 0, endUtf16: 2, text: "トウキョウ" },
      { startUtf16: 2, endUtf16: 3, text: "ト" },
    ],
    properties: { fontId: 0, phoneticType: "Hiragana", alignment: null },
    visible: true,
  });
  assert.throws(
    () => workbook.phonetics("Missing"),
    (error) => error.code === "interop.sheet.not_found" && !("limit" in error.details),
  );

  const widened = await workbook.applyChangesV2(workbook.summary().semanticRevision, [
    { kind: "setTableRange", tableId: 1, range: "A1:C3" },
    { kind: "setSheetAutoFilter", sheet: "Filter", range: "A1:C3" },
  ]);
  assert.deepEqual(widened.changedTableIds, [1]);
  const presentation = await workbook.applyChangesV2(widened.resultRevision, [
    { kind: "setFrozenPane", sheet: "Filter", rows: 2, columns: 1 },
    {
      kind: "setPhonetics",
      sheet: "Data",
      address: "A2",
      runs: [{ startUtf16: 0, endUtf16: 5, text: "ノース" }],
      visible: false,
      properties: { alignment: "center" },
    },
    { kind: "clearPhonetics", sheet: "Data", address: "D2" },
  ]);
  assert.equal(presentation.resultRevision, widened.resultRevision);
  const reopened = await Workbook.fromBytes(await workbook.editsToBytes());
  const [reopenedData, reopenedFilter] = reopened.summary().sheets;
  assert.equal(reopenedData.tables[0].columns[2].name, "Region");
  assert.equal(reopenedFilter.autoFilter, "A1:C3");
  assert.deepEqual(reopenedFilter.frozenPane, { rows: 2, columns: 1 });
  assert.deepEqual(reopened.phonetics("Data").entries[0].properties, {
    fontId: 0,
    phoneticType: null,
    alignment: "center",
  });
  await assert.rejects(
    () =>
      workbook.applyChangesV2(presentation.resultRevision, [
        { kind: "setPhonetics", sheet: "Data", address: "A3", runs: [{ start: 0 }] },
      ]),
    (error) => error.code === "interop.input.invalid",
  );

  await assert.rejects(
    Workbook.fromBytes(bytes, { readLimits: { maxPhoneticRunsPerItem: 1 } }),
    (error) => {
      assert.equal(error.code, "xlsx.too_many_phonetic_runs");
      assert.deepEqual(error.details.limit, { name: "max_phonetic_runs_per_item", observed: 2 });
      return true;
    },
  );
  const limited = Workbook.create();
  limited.setFormula("Sheet1", "A1", "=1+2+3+4+5");
  await limited.calculate({ calculationLimits: { maxFormulaTokens: 3 } });
  const result = limited.readRange("Sheet1", "A1", "A1").cells[0].calculated;
  assert.equal(result.code, "calculation.resource_limit_exceeded");
  assert.equal(result.limit, "max_formula_tokens");
  await assert.rejects(
    limited.calculateTargets([{ sheet: "Sheet1", start: "A1", end: "A3" }], {
      limits: { maxResultCells: 2 },
    }),
    (error) => {
      assert.equal(error.code, "calculation.target.target_limit_exceeded");
      assert.deepEqual(error.details.limit, { requestedCellCount: 3 });
      return true;
    },
  );
  limited.close();
  reopened.close();
  workbook.close();
}

async function assertRangeValues() {
  const workbook = Workbook.create();
  const receipt = await workbook.writeValues("Sheet1", "B2", [
    [{ kind: "number", value: 1.5 }, { kind: "text", value: "a" }],
    [{ kind: "logical", value: true }, { kind: "error", value: "#N/A" }],
  ]);
  assert.equal(receipt.resultRevision, 1n);
  assert.equal(receipt.appliedChangeCount, 4);
  assert.deepEqual(workbook.readValues("sheet1", "A2", "C3"), [
    [{ kind: "blank" }, { kind: "number", value: 1.5 }, { kind: "text", value: "a" }],
    [{ kind: "blank" }, { kind: "logical", value: true }, { kind: "error", value: "#N/A" }],
  ]);
  workbook.setFormula("Sheet1", "D2", "=B2*2");
  workbook.setFormula("Sheet1", "D3", "=NOT_A_FUNCTION(1)");
  assert.deepEqual(workbook.readValues("Sheet1", "D2", "D2"), [[{ kind: "blank" }]]);
  await workbook.calculate();
  const [[doubled], [unavailable]] = workbook.readValues("Sheet1", "D2", "D3");
  assert.deepEqual(doubled, { kind: "number", value: 3 });
  assert.equal(unavailable.kind, "unavailable");
  assert.equal(unavailable.code, "calculation.unsupported_function");
  for (const rows of [[], [[]], [[{ kind: "blank" }], []]]) {
    await assert.rejects(
      () => workbook.writeValues("Sheet1", "A1", rows),
      (error) => error.code === "interop.change.invalid",
    );
  }
  await assert.rejects(
    () => workbook.writeValues("Sheet1", "A1", [[{ kind: "blank", value: 1 }]]),
    (error) => error.details.detail === "rows[0][0].value is not supported",
  );
  await assert.rejects(
    () => workbook.writeValues("Sheet1", "A1", [[{ kind: "unsupported" }]]),
    (error) => error.code === "interop.input.invalid" && error.details.detail.includes("rows[0][0]"),
  );
  assert.throws(
    () => workbook.readValues("Sheet1", "A1", "B1048576"),
    (error) => error.code === "interop.page.limit_exceeded",
  );
  assert.equal(workbook.summary().semanticRevision, 3n);
  workbook.close();
}

async function assertRangeReadForms() {
  const workbook = Workbook.create();
  workbook.setNumber("Sheet1", "A1", 1);
  workbook.setFormula("Sheet1", "C2", "=A1*3");
  await workbook.calculate();
  const plain = workbook.readRange("Sheet1", "A1", "C2");
  assert.equal(plain.cells.length, 6);
  assert.equal("values" in plain || "rows" in plain, false);
  const sparse = workbook.readRange("Sheet1", "A1", "C2", { omitEmpty: true, valuesOnly: true });
  assert.deepEqual(sparse.cells, []);
  assert.deepEqual(sparse.values, [
    { address: "A1", value: { kind: "number", value: 1 } },
    { address: "C2", value: { kind: "number", value: 3 } },
  ]);
  const compact = workbook.readRange("Sheet1", "A1", "C2", {
    offset: 1,
    compact: true,
    omitEmpty: true,
  });
  assert.deepEqual(compact.rows, [
    [],
    [{ kind: "blank" }, { kind: "blank" }, { kind: "number", value: 3 }],
  ]);
  const prefix = workbook.readRange("Sheet1", "A1", "C2", { maxBytes: 700 });
  assert.ok(prefix.cells.length > 0 && prefix.cells.length < 6);
  assert.equal(prefix.nextOffset, prefix.cells.length);
  assert.throws(
    () => workbook.readRange("Sheet1", "A1", "C2", { maxBytes: 50 }),
    (error) => error.code === "interop.page.byte_limit_exceeded",
  );
  assert.throws(
    () => workbook.readRange("Sheet1", "A1", "C2", { compact: 1 }),
    (error) => error.code === "interop.input.invalid",
  );
  workbook.close();
}

async function assertAbortSignal() {
  const workbook = Workbook.create();
  const changes = [
    { kind: "setValue", sheet: "Sheet1", address: "A1", value: { kind: "number", value: 1 } },
  ];
  for (let row = 2; row <= 25_000; row += 1) {
    changes.push({
      kind: "setFormula",
      sheet: "Sheet1",
      address: `A${row}`,
      formula: `=A${row - 1}+1`,
    });
  }
  await workbook.applyChanges(0n, changes);
  const cancelled = (code) => (error) => {
    assert.ok(error instanceof CellRuneError);
    assert.equal(error.code, code);
    return true;
  };

  // A signal aborted before the call cancels the calculation before it runs.
  const aborted = AbortSignal.abort();
  await assert.rejects(workbook.calculate({ signal: aborted }), cancelled("session.cancelled"));
  await assert.rejects(
    workbook.recalculate({ mode: "full", signal: aborted }),
    cancelled("session.cancelled"),
  );
  await assert.rejects(
    workbook.calculateTargets([{ sheet: "Sheet1", start: "A25000" }], { signal: aborted }),
    cancelled("calculation.target.cancelled"),
  );
  await assert.rejects(
    workbook.previewChanges(workbook.summary().semanticRevision, changes.slice(0, 1), {
      signal: aborted,
    }),
    cancelled("session.cancelled"),
  );
  assert.equal(workbook.calculationActive(), false);

  // Aborting a running calculation cancels it cooperatively and installs nothing.
  const controller = new AbortController();
  const running = workbook.calculate({ signal: controller.signal });
  controller.abort();
  await assert.rejects(running, cancelled("session.cancelled"));
  assert.equal(workbook.readRange("Sheet1", "A2", "A2").cells[0].calculated, null);

  // Without an abort the same call completes, and a later abort changes nothing.
  const finished = new AbortController();
  const report = await workbook.calculate({ signal: finished.signal });
  finished.abort();
  assert.equal(report.unavailableCount, 0);
  assert.deepEqual(workbook.readRange("Sheet1", "A3", "A3").cells[0].calculated, {
    kind: "value",
    value: { kind: "number", value: 3 },
  });
  await assert.rejects(
    workbook.calculate({ signal: "abort" }),
    (error) => error.code === "interop.input.invalid",
  );
  workbook.close();
}

async function assertDependencies() {
  const workbook = Workbook.create();
  workbook.setFormula("Sheet1", "B1", "=SUM(A1:A3)");
  workbook.setFormula("Sheet1", "C1", '=B1+INDIRECT("A2")');
  assert.throws(
    () => workbook.precedents("Sheet1", "C1"),
    (error) => error.code === "interop.calculation.required",
  );
  await workbook.calculate();
  const precedents = workbook.precedents("sheet1", "C1");
  assert.equal(precedents.dynamic, true);
  assert.ok(
    precedents.entries.some(
      (entry) => entry.range === "B1" && entry.kind === "value" && entry.sheetName === "Sheet1",
    ),
  );
  assert.deepEqual(workbook.precedents("Sheet1", "B1").entries, [
    { sheetId: 1, sheetName: "Sheet1", range: "A1:A3", kind: "value" },
  ]);
  const dependents = workbook.dependents("Sheet1", "A1", { limit: 1 });
  assert.deepEqual(dependents.entries, [
    { cell: { sheetId: 1, sheetName: "Sheet1", address: "B1" }, dynamic: false },
  ]);
  assert.equal(dependents.unlistedDynamicFormulas, 1);
  assert.throws(
    () => workbook.dependents("Sheet1", "A1", { offset: 2 }),
    (error) => error.code === "interop.page.offset_out_of_range",
  );
  workbook.close();
}

async function assertDataValidations() {
  const workbook = await Workbook.fromBytes(fs.readFileSync(SHEET_METADATA_FIXTURE));
  const page = workbook.dataValidations("data", { limit: 2 });
  assert.deepEqual([page.sheet, page.total, page.nextOffset], ["Data", 3, 2]);
  assert.deepEqual(page.entries[0], {
    ranges: ["A1:A5", "C1"],
    validationType: "list",
    operator: "between",
    formula1: '"Yes,No"',
    formula2: null,
    allowBlank: true,
    inCellDropdown: true,
    showInputMessage: false,
    showErrorMessage: true,
    errorStyle: "warning",
    errorTitle: null,
    errorMessage: "Pick one",
    promptTitle: null,
    promptMessage: null,
  });
  const whole = page.entries[1];
  assert.deepEqual([whole.validationType, whole.operator], ["whole", "notBetween"]);
  assert.deepEqual([whole.formula1, whole.formula2], ["1", "9"]);
  assert.equal(whole.inCellDropdown, false);
  assert.equal(whole.promptMessage, "Outside 1-9");
  const rest = workbook.dataValidations("Data", { offset: 2 });
  assert.equal(rest.entries[0].formula1, "Lists!$A$1:$A$2");
  assert.equal(rest.nextOffset, null);
  assert.deepEqual(workbook.dataValidations("Lists").entries, []);
  for (const [operation, code] of [
    [() => workbook.dataValidations("Missing"), "interop.sheet.not_found"],
    [() => workbook.dataValidations("Data", { offset: 4 }), "interop.page.offset_out_of_range"],
    [() => workbook.dataValidations("Data", { cursor: 1 }), "interop.input.invalid"],
  ]) {
    assert.throws(operation, (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, code);
      return true;
    });
  }

  // A rule read back is a rule to write.
  const original = workbook.dataValidations("Data").entries;
  const revision = workbook.summary().semanticRevision;
  const roles = { ...page.entries[0], ranges: ["F2:F10"], formula1: "Lists!$A$1:$A$2" };
  const receipt = await workbook.applyChangesV2(revision, [
    { kind: "setDataValidation", sheet: "Data", rule: roles },
    { kind: "clearDataValidations", sheet: "Data", ranges: ["A3:A5"] },
  ]);
  assert.equal(receipt.resultRevision, revision, "rule edits keep the semantic revision");
  const edited = workbook.dataValidations("Data").entries;
  assert.deepEqual(edited[0].ranges, ["A1:A2", "C1"]);
  assert.deepEqual(edited.at(-1), roles);
  const reopened = await Workbook.fromBytes(await workbook.editsToBytes());
  const sorted = (rules) => rules.map((rule) => JSON.stringify(rule)).sort();
  assert.deepEqual(sorted(reopened.dataValidations("Data").entries), sorted(edited));
  reopened.close();
  assert.equal(receipt.inverse.changes[0].kind, "setDataValidations");
  await workbook.applyChangesV2(revision, receipt.inverse.changes);
  assert.deepEqual(workbook.dataValidations("Data").entries, original);
  await assert.rejects(
    () =>
      workbook.applyChangesV2(revision, [
        { kind: "setDataValidation", sheet: "Data", rule: { ...roles, formula1: null } },
      ]),
    validationError("validation.data_validation_formula_missing"),
  );
  await assert.rejects(
    () =>
      workbook.applyChangesV2(revision, [
        { kind: "setDataValidation", sheet: "Data", rule: { ...roles, allowBlank: "yes" } },
      ]),
    (error) => error instanceof CellRuneError && error.code === "interop.input.invalid",
  );
  workbook.close();
}

async function assertFormats() {
  const workbook = await Workbook.fromBytes(fs.readFileSync(SHEET_METADATA_FIXTURE));
  const page = workbook.readFormats("Data", "A1", "B1");
  const styled = page.cells[0].format;
  assert.equal(styled.font.name, "Arial");
  assert.deepEqual(styled.font.color, { kind: "argb", argb: "FFFF0000", tint: 0 });
  assert.deepEqual(styled.fill, {
    kind: "pattern",
    pattern: "solid",
    foreground: { kind: "argb", argb: "FFFFFF00", tint: 0 },
    background: null,
  });
  assert.equal(styled.alignment.horizontal, "center");
  assert.equal(styled.alignment.wrapText, true);
  assert.deepEqual(styled.border.bottom, {
    style: "thin",
    color: { kind: "indexed", index: 64, tint: 0 },
  });
  assert.equal(page.cells[1].format.font.name, "Calibri");
  assert.deepEqual(page.columnWidths, [{ first: 1, last: 2, width: 18.5 }]);
  assert.deepEqual(page.rowHeights, [{ row: 1, height: 24 }]);
  workbook.close();

  const created = Workbook.create();
  const revision = created.summary().semanticRevision;
  const receipt = await created.applyChangesV2(revision, [
    {
      kind: "setCellFormat",
      sheet: "Sheet1",
      address: "B2",
      font: { bold: true, size: 14 },
      border: { diagonal: { style: "hair" }, diagonalUp: true },
      alignment: { wrapText: true, textRotation: 90 },
    },
    { kind: "setColumnWidth", sheet: "Sheet1", first: 2, last: 2, width: 25 },
    { kind: "setRowHeight", sheet: "Sheet1", row: 2, height: 30 },
  ]);
  assert.equal(receipt.resultRevision, revision);
  await created.calculate();
  const reopened = await Workbook.fromBytes(await created.toBytes());
  const edited = reopened.readFormats("Sheet1", "B2", "B2");
  const format = edited.cells[0].format;
  assert.equal(format.font.bold, true);
  assert.equal(format.font.size, 14);
  assert.deepEqual(format.border.diagonal, { style: "hair", color: null });
  assert.equal(format.border.diagonalUp, true);
  assert.equal(format.alignment.wrapText, true);
  assert.equal(format.alignment.textRotation, 90);
  assert.deepEqual(edited.columnWidths, [{ first: 2, last: 2, width: 25 }]);
  assert.deepEqual(edited.rowHeights, [{ row: 2, height: 30 }]);
  await assert.rejects(
    () =>
      reopened.applyChangesV2(reopened.summary().semanticRevision, [
        { kind: "setCellFormat", sheet: "Sheet1", address: "A1", font: { weight: 700 } },
      ]),
    (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, "interop.input.invalid");
      return true;
    },
  );
  created.close();
  reopened.close();
}

async function assertAnnotations() {
  const workbook = await Workbook.fromBytes(fs.readFileSync(SHEET_METADATA_FIXTURE));
  assert.deepEqual(workbook.hyperlinks("Data").entries, [
    {
      range: "B4",
      target: "https://example.com/docs?a=1&b=2",
      location: null,
      display: "Docs",
      tooltip: "Open the docs",
    },
    { range: "B5:C5", target: null, location: "Lists!A1", display: "Lists", tooltip: null },
  ]);
  const comments = workbook.comments("Data", { limit: 1 });
  assert.deepEqual(comments.entries, [
    { address: "A1", author: "Ana", text: "Ana: check & confirm" },
  ]);
  assert.equal(comments.nextOffset, 1);
  assert.equal(workbook.comments("Data", { offset: 1 }).entries[0].author, "Bo");
  assert.equal(workbook.hyperlinks("Lists").total, 0);
  assert.throws(() => workbook.comments("Missing"), (error) => {
    assert.ok(error instanceof CellRuneError);
    assert.equal(error.code, "interop.sheet.not_found");
    return true;
  });
  workbook.close();
}

async function assertCsvLimits() {
  const input = Buffer.from("1,2\r\n3,4\r\n");
  const workbook = Workbook.fromCsv(input, { maxCells: 4 });
  assert.deepEqual(await workbook.toCsv("Sheet1", { maxCells: 4 }), input);
  for (const [operation, code] of [
    [async () => Workbook.fromCsv(input, { maxCells: 3 }), "csv.read.too_many_cells"],
    [() => workbook.toCsv("Sheet1", { maxCells: 3 }), "csv.write.too_many_cells"],
    [() => workbook.toCsv("Sheet1", { maxCells: -1 }), "interop.input.invalid"],
    [() => workbook.toCsv("Sheet1", { maxCells: 1.5 }), "interop.input.invalid"],
  ]) {
    await assert.rejects(operation, (error) => {
      assert.ok(error instanceof CellRuneError);
      assert.equal(error.code, code);
      return true;
    });
  }
}

async function assertCsv() {
  const workbook = Workbook.fromCsv(
    Buffer.from('item;amount\r\n"Widget; large";2.5\r\n'),
    { sheetName: "Import", delimiter: ";" },
  );
  const page = workbook.readRange("Import", "A2", "B2");
  assert.deepEqual(page.cells[0].sourceValue, { kind: "text", value: "Widget; large" });
  assert.deepEqual(page.cells[1].sourceValue, { kind: "number", value: 2.5 });
  assert.equal((await workbook.toCsv("Import")).toString("utf8"), "item,amount\r\nWidget; large,2.5\r\n");
  workbook.setFormula("Import", "C2", "=B2*2");
  await assert.rejects(() => workbook.toCsv("Import"), (error) => {
    assert.equal(error.code, "interop.calculation.required");
    return true;
  });
  await workbook.calculate();
  assert.equal(
    (await workbook.toCsv("Import")).toString("utf8"),
    "item,amount,\r\nWidget; large,2.5,5\r\n",
  );
  assert.throws(() => Workbook.fromCsv(Buffer.from('"open')), (error) => {
    assert.ok(error instanceof CellRuneError);
    assert.equal(error.code, "csv.read.unterminated_quote");
    return true;
  });
  workbook.close();
}

async function assertSheetAuthoring() {
  const workbook = Workbook.create();
  const receipt = await workbook.applyChangesV2(workbook.summary().semanticRevision, [
    { kind: "setValue", sheet: "Sheet1", address: "A1", value: { kind: "number", value: 1 } },
    { kind: "setValue", sheet: "Sheet1", address: "B2", value: { kind: "number", value: 2 } },
    { kind: "mergeCells", sheet: "Sheet1", range: "A1:B2" },
    { kind: "setRowsHidden", sheet: "Sheet1", first: 4, last: 5, hidden: true },
    { kind: "setColumnsHidden", sheet: "Sheet1", first: 4, last: 4, hidden: true },
    { kind: "setRowOutline", sheet: "Sheet1", first: 7, last: 8, level: 1 },
    { kind: "setHyperlink", sheet: "Sheet1", range: "C1", target: "https://example.com" },
    { kind: "setComment", sheet: "Sheet1", address: "C5", text: "Check", author: "Ana" },
    { kind: "setTabColor", sheet: "Sheet1", color: { kind: "argb", argb: "FFFF0000" } },
  ]);
  assert.deepEqual(receipt.inverse.unrestored, []);
  const kinds = new Set(receipt.inverse.changes.map((change) => change.kind));
  for (const kind of ["unmergeCells", "setRowsHidden", "clearHyperlinks", "clearComment"]) {
    assert.ok(kinds.has(kind), kind);
  }
  await workbook.calculate();
  const reopened = await Workbook.fromBytes(await workbook.toBytes());
  const [sheet] = reopened.summary().sheets;
  assert.deepEqual(sheet.mergedRanges, ["A1:B2"]);
  assert.deepEqual(sheet.hiddenRows, ["4:5"]);
  assert.deepEqual(sheet.hiddenColumns, ["D:D"]);
  assert.deepEqual(sheet.rowOutlines, [{ first: 7, last: 8, level: 1, collapsed: false }]);
  assert.deepEqual(sheet.tabColor, { kind: "argb", argb: "FFFF0000", tint: 0 });
  assert.equal(reopened.hyperlinks("Sheet1").entries[0].target, "https://example.com");
  assert.deepEqual(reopened.comments("Sheet1").entries, [
    { address: "C5", author: "Ana", text: "Check" },
  ]);
  await workbook.applyChangesV2(workbook.summary().semanticRevision, receipt.inverse.changes);
  const [undone] = workbook.summary().sheets;
  assert.deepEqual(undone.mergedRanges, []);
  assert.equal("tabColor" in undone || "hiddenColumns" in undone, false);
  assert.equal(workbook.comments("Sheet1").total, 0);
  await assert.rejects(
    () =>
      workbook.applyChangesV2(workbook.summary().semanticRevision, [
        { kind: "clearRange", sheet: "Sheet1", range: "A1", content: "everything" },
      ]),
    (error) => error instanceof CellRuneError && error.code === "interop.input.invalid",
  );
}

async function main() {
  await assertSheetStructureChanges();
  await assertGridEdits();
  await assertDeleteSheet();
  await assertImportSheet();
  await assertSurfaceAuthoring();
  await assertSheetAuthoring();
  await assertRangeValues();
  await assertRangeReadForms();
  await assertAbortSignal();
  await assertDependencies();
  await assertCsv();
  await assertCsvLimits();
  await assertAnnotations();
  await assertFormats();
  await assertDataValidations();
  await assertIncompleteSaveNamesCells();
  await assertDiagnostics();
  assertFormulaCheck();
  await assertFormulaEvaluation();
  await assertIssueCells();
  await assertDisplayText();
  await assertAffectedFormulas();
  await assertTimeouts();
  await assertCapabilityScan();
  await assertLimits();
  await assertWriteLimits();
  await assertEditsSave();
  await require("./function-usage.cjs")();
  await require("./compatibility.cjs")();
  assertCatalogContract();
  await assertPreviewContract();
  await assertExactNumbers();
  await assertRandomSeed();
  await assertLocaleProfile();
  assertDisplayFormat();
  await assertVolatileInputRecalculation();
  const corpusPath = path.join(__dirname, "..", "..", "..", "binding-contract", "v1.json");
  const corpus = JSON.parse(fs.readFileSync(corpusPath, "utf8"));
  const definedNameCorpusPath = path.join(
    __dirname,
    "..",
    "..",
    "..",
    "binding-contract",
    "defined-name-v1.json",
  );
  const definedNameCorpus = JSON.parse(
    fs.readFileSync(definedNameCorpusPath, "utf8"),
  );
  const tableContractPath = path.join(
    __dirname,
    "..",
    "..",
    "..",
    "binding-contract",
    "table-authoring-v2.json",
  );
  const tableContract = JSON.parse(
    fs.readFileSync(tableContractPath, "utf8"),
  );
  assert.equal(definedNameCorpus.schema_version, 1);
  const workbook = Workbook.create();
  const fingerprint = workbook.summary().fingerprint;
  assert.equal(fingerprint.schemaVersion, 7);
  assert.match(fingerprint.digestHex, /^[0-9a-f]{64}$/u);
  for (const operation of corpus.operations) {
    if (operation.kind === "set_number") {
      workbook.setNumber(operation.sheet, operation.address, operation.value);
    } else if (operation.kind === "set_formula") {
      workbook.setFormula(operation.sheet, operation.address, operation.formula);
    } else if (operation.kind === "set_dynamic_formula") {
      workbook.setFormula(operation.sheet, operation.address, operation.formula, {
        dynamicRange: operation.dynamic_range,
      });
    } else {
      assert.fail(`unknown corpus operation: ${operation.kind}`);
    }
  }
  const report = await workbook.calculate();
  assert.equal(report.unavailableCount, 0);
  const page = workbook.readRange("Sheet1", "A1", "AU2", { limit: 100 });
  const values = new Map();
  for (const cell of page.cells) {
    const value =
      cell.calculated?.kind === "value"
        ? cell.calculated.value
        : cell.sourceValue;
    if (value.kind === "number") {
      values.set(cell.address, value.value);
    }
  }
  for (const expected of corpus.expected_numbers) {
    assert.equal(values.get(expected.address), expected.value);
  }

  workbook.setNumber("Sheet1", "H1", 0.05);
  workbook.setFormula(
    "Sheet1",
    "I1",
    "=ACCRINT(DATE(2024,1,1),DATE(2024,7,1),DATE(2025,1,1),H1,1000,2)",
  );
  const fixedIncomeUsage = (await workbook.functionUsage()).entries.find(
    (entry) => entry.name === "ACCRINT",
  );
  assert.notEqual(fixedIncomeUsage, undefined);
  assert.equal(fixedIncomeUsage.supported, true);
  assert.equal(fixedIncomeUsage.callCount, 1n);
  assert.deepEqual(fixedIncomeUsage.sampleCells, [
    { sheetId: 1, sheetName: "Sheet1", address: "I1" },
  ]);
  await workbook.recalculate({ mode: "full" });
  let accrued = workbook.readRange("Sheet1", "I1", "I1", { limit: 1 }).cells[0];
  assert.equal(accrued.calculated.value.kind, "number");
  assert.equal(accrued.calculated.value.value, 50);
  workbook.setNumber("Sheet1", "H1", 0.06);
  const fixedIncomeDelta = await workbook.recalculate({ mode: "incremental" });
  assert.equal(fixedIncomeDelta.mode, "incremental");
  assert.equal(fixedIncomeDelta.dirtyCount, 1);
  assert.equal(fixedIncomeDelta.evaluatedCount, 1);
  assert.deepEqual(
    fixedIncomeDelta.changedCells.map((cell) => cell.cell.address),
    ["I1"],
  );
  accrued = workbook.readRange("Sheet1", "I1", "I1", { limit: 1 }).cells[0];
  assert.equal(accrued.calculated.value.kind, "number");
  assert.equal(accrued.calculated.value.value, 60);

  workbook.setFormula("Sheet1", "A3", "=0.1+0.2-0.3");
  workbook.setFormula("Sheet1", "A4", "=RATE(360,-6,1000,0,0,0.5)");
  await workbook.recalculate({ mode: "full" });
  const defaults = workbook.readRange("Sheet1", "A3", "A4", { limit: 2 }).cells;
  assert.equal(defaults[0].calculated.value.value, 0);
  assert.equal(defaults[1].calculated.value.value, "#NUM!");
  await workbook.recalculate({
    mode: "full",
    arithmeticSemantics: "ieee_754",
    financialSolverSemantics: "extended_search",
  });
  const legacy = workbook.readRange("Sheet1", "A3", "A4", { limit: 2 }).cells;
  assert.notEqual(legacy[0].calculated.value.value, 0);
  assert.ok(Math.abs(legacy[1].calculated.value.value - 0.005005825) < 1e-9);
  await assert.rejects(
    workbook.calculate({ arithmeticSemantics: "binary" }),
    (error) =>
      error instanceof CellRuneError &&
      error.code === "interop.calculation.arithmetic_semantics_invalid",
  );
  await assert.rejects(
    workbook.calculate({ financialSolverSemantics: "unbounded" }),
    (error) =>
      error instanceof CellRuneError &&
      error.code ===
        "interop.calculation.financial_solver_semantics_invalid",
  );

  for (const sheetName of definedNameCorpus.sheets) {
    workbook.addSheet(sheetName);
  }
  await workbook.applyChanges(
    workbook.summary().semanticRevision,
    definedNameCorpus.defined_names.map((item) => ({
      kind: "setDefinedName",
      name: item.name,
      scopeSheet: item.scope_sheet,
      formula: item.formula,
      hidden: item.hidden,
    })),
  );
  const listedNames = workbook.definedNames();
  assert.equal(listedNames.total, definedNameCorpus.defined_names.length);
  const identity = (name, scope, hidden) => `${name}|${scope ?? ""}|${hidden}`;
  assert.deepEqual(
    listedNames.entries
      .map((entry) => identity(entry.name, entry.scopeSheet, entry.hidden))
      .sort(),
    definedNameCorpus.defined_names
      .map((item) => identity(item.name, item.scope_sheet, item.hidden))
      .sort(),
  );
  assert.equal(
    listedNames.entries.find(
      (entry) => entry.name === "Target" && entry.scopeSheet === "Sheet1",
    ).formula,
    "=Sheet1!B2",
  );
  assert.deepEqual(
    workbook.definedNames({ offset: 1, limit: 1 }).entries,
    listedNames.entries.slice(1, 2),
  );
  assert.deepEqual(
    workbook.inspectDefinedName("WorkbookAlias", { currentSheet: "Sheet1" })
      .result,
    {
      kind: "rectangular",
      sheetId: 1,
      sheetName: "Sheet1",
      range: "A1:A1",
    },
  );
  assert.deepEqual(
    workbook.inspectDefinedName("LocalAlias", { currentSheet: "Sheet1" }).result,
    {
      kind: "rectangular",
      sheetId: 1,
      sheetName: "Sheet1",
      range: "B2:B2",
    },
  );
  assert.deepEqual(workbook.inspectDefinedName("QualifiedLocal").result, {
    kind: "rectangular",
    sheetId: 1,
    sheetName: "Sheet1",
    range: "B2:B2",
  });
  assert.deepEqual(workbook.inspectDefinedName("ExplicitSingleSpan").result, {
    kind: "threeDimensional",
    sheetSpan: {
      startSheetId: 2,
      startSheetName: "Middle",
      endSheetId: 2,
      endSheetName: "Middle",
    },
    range: "D4:D4",
  });
  assert.deepEqual(workbook.inspectDefinedName("Dynamic").result, {
    kind: "dynamicFormula",
    dynamicKind: "offset",
    formula: "=OFFSET(Sheet1!A1,1,0)",
  });
  assert.equal(
    workbook.inspectDefinedName("IndirectDynamic").result.dynamicKind,
    "indirect",
  );
  assert.equal(
    workbook.inspectDefinedName("SpillDynamic").result.dynamicKind,
    "spill",
  );
  assert.equal(
    workbook.inspectDefinedName("MixedDynamic").result.dynamicKind,
    "mixed",
  );
  const areas = workbook.inspectDefinedName("Areas").result;
  assert.equal(areas.kind, "nonRectangular");
  assert.deepEqual(
    areas.areas.map((area) => area.kind),
    ["rectangular", "rectangular", "threeDimensional", "rectangular"],
  );
  assert.deepEqual(areas.areas[2].sheetSpan, {
    startSheetId: 1,
    startSheetName: "Sheet1",
    endSheetId: 3,
    endSheetName: "Sheet3",
  });
  assert.equal(
    workbook.inspectDefinedName("ConstantValue").result.kind,
    "constant",
  );
  assert.deepEqual(workbook.inspectDefinedName("ExternalValue").result, {
    kind: "externalReference",
    locator: null,
    workbook: "Book.xlsx",
    sheet: "Data",
    sheetEnd: null,
    targetKind: "reference",
    targetText: "A1",
  });
  assert.equal(
    workbook.inspectDefinedName("InvalidValue").result.reason,
    "invalid_reference",
  );
  assert.equal(
    workbook.inspectDefinedName("CallableValue").result.reason,
    "non_reference_expression",
  );
  assert.deepEqual(workbook.inspectDefinedName("Missing").result, {
    kind: "notFound",
  });
  assert.throws(
    () =>
      workbook.inspectDefinedName("Areas", { currentSheet: "missing" }),
    (error) =>
      error instanceof CellRuneError &&
      error.code === "interop.sheet.not_found",
  );
  assert.throws(
    () => workbook.inspectDefinedName("Areas", { current_sheet: "Sheet1" }),
    (error) =>
      error instanceof CellRuneError &&
      error.code === "interop.input.invalid" &&
      error.details.detail === "options.current_sheet is not supported",
  );

  await workbook.recalculate({ mode: "full" });
  const bytes = await workbook.toBytes();
  const temporaryDirectory = fs.mkdtempSync(
    path.join(os.tmpdir(), "cellrune-binding-"),
  );
  const savedPath = path.join(temporaryDirectory, "saved.xlsx");
  const writeReport = await workbook.save(savedPath);
  const outputSha256 = crypto
    .createHash("sha256")
    .update(fs.readFileSync(savedPath))
    .digest("hex");
  assert.equal(writeReport.outputSha256, outputSha256);
  fs.rmSync(temporaryDirectory, { force: true, recursive: true });
  const reopened = await Workbook.fromBytes(bytes);
  assert.equal(reopened.summary().documentKind, "xlsx");
  assert.equal(
    reopened.inspectDefinedName("Dynamic").result.kind,
    "dynamicFormula",
  );
  assert.deepEqual(
    reopened.inspectDefinedName("ExplicitSingleSpan").result,
    workbook.inspectDefinedName("ExplicitSingleSpan").result,
  );
  assert.deepEqual(
    reopened.inspectDefinedName("ExternalValue").result,
    workbook.inspectDefinedName("ExternalValue").result,
  );
  assert.throws(
    () => reopened.setNumber("Sheet1", corpus.invalid_address, 1),
    (error) =>
      error instanceof CellRuneError &&
      error.code === corpus.invalid_address_code &&
      error.kind === "validation",
  );

  const tableWorkbook = await Workbook.openPath(
    path.join(path.dirname(tableContractPath), tableContract.fixture),
  );
  await assert.rejects(
    () =>
      tableWorkbook.applyChanges(tableWorkbook.summary().semanticRevision, [
        {
          kind: "renameTable",
          tableId: tableContract.table_id,
          newDisplayName: tableContract.new_display_name,
        },
      ]),
    (error) =>
      error instanceof CellRuneError &&
      error.code === "interop.input.invalid",
  );
  await assert.rejects(
    () =>
      tableWorkbook.applyChangesV2(
        tableWorkbook.summary().semanticRevision,
        [
          {
            kind: "renameTable",
            tableId: tableContract.table_id,
            newDisplayName: tableContract.new_display_name,
            unexpected: true,
          },
        ],
      ),
    (error) =>
      error instanceof CellRuneError &&
      error.code === "interop.input.invalid" &&
      error.details.detail === "changes[0].unexpected is not supported",
  );
  await assert.rejects(
    () =>
      tableWorkbook.applyChangesV2(
        tableWorkbook.summary().semanticRevision,
        [
          {
            kind: "setValue",
            sheet: "Data",
            address: "F1",
            value: { kind: "number", value: 1, unexpected: true },
          },
        ],
      ),
    (error) =>
      error instanceof CellRuneError &&
      error.code === "interop.input.invalid" &&
      error.details.detail ===
        "changes[0].value.unexpected is not supported",
  );
  const tableReceipt = await tableWorkbook.applyChangesV2(
    tableWorkbook.summary().semanticRevision,
    [
      {
        kind: "renameTable",
        tableId: tableContract.table_id,
        newDisplayName: tableContract.new_display_name,
      },
      {
        kind: "renameTableColumn",
        tableId: tableContract.table_id,
        columnId: tableContract.column_id,
        newName: tableContract.new_column_name,
      },
      {
        kind: "setTableRange",
        tableId: tableContract.table_id,
        range: tableContract.expected_range,
      },
    ],
  );
  assert.equal(tableReceipt.schemaVersion, tableContract.schema_version);
  assert.deepEqual(tableReceipt.changedTableIds, [tableContract.table_id]);
  assertTableAuthoringResult(tableWorkbook, tableContract);
  await tableWorkbook.recalculate({ mode: "full" });
  const reopenedTableWorkbook = await Workbook.fromBytes(
    await tableWorkbook.toBytes({ invalidateUnavailable: true }),
  );
  assertTableAuthoringResult(reopenedTableWorkbook, tableContract);
}

async function assertPreviewContract() {
  const workbook = Workbook.create();
  const initial = await workbook.applyChanges(0n, [
    {
      kind: "setValue",
      sheet: "Sheet1",
      address: "A1",
      value: { kind: "number", value: 1 },
    },
    {
      kind: "setFormula",
      sheet: "Sheet1",
      address: "A2",
      formula: "=A1+1",
    },
    {
      kind: "setFormula",
      sheet: "Sheet1",
      address: "A3",
      formula: "=A1*2",
    },
  ]);
  const preview = await workbook.previewChanges(initial.resultRevision, [
    {
      kind: "setValue",
      sheet: "Sheet1",
      address: "A1",
      value: { kind: "number", value: 4 },
    },
  ]);
  assert.equal(preview.report.baseRevision, initial.resultRevision);
  assert.equal(preview.report.resultRevision, initial.resultRevision + 1n);
  assert.equal(preview.report.calculationOptions.limits.maxArrayCells, 1_000_000);
  const page = workbook.previewChangesPage(preview.previewId, {
    section: "preview_results",
    limit: 1,
  });
  assert.equal(page.previewId, preview.previewId);
  assert.equal(page.items.length, 1);
  assert.notEqual(page.nextCursor, null);
  const rest = workbook.previewChangesPage(preview.previewId, {
    section: "preview_results",
    cursor: page.nextCursor,
  });
  assert.equal(rest.nextCursor, null);
  assert.equal(page.items.length + rest.items.length, rest.totalCount);
  const receipt = await workbook.commitPreview(preview.previewId);
  assert.equal(receipt.edit.resultRevision, preview.report.resultRevision);
  assert.throws(
    () => workbook.previewChangesPage(preview.previewId, { section: "affected" }),
    (error) =>
      error instanceof CellRuneError && error.code === "interop.preview.not_found",
  );
}

function assertTableAuthoringResult(workbook, contract) {
  const tables = workbook.summary().sheets[0].tables;
  const table = tables.find((candidate) => candidate.id === contract.table_id);
  assert.ok(table);
  assert.equal(table.id, contract.table_id);
  assert.equal(table.name, contract.new_display_name);
  assert.equal(table.displayName, contract.new_display_name);
  assert.equal(table.range, contract.expected_range);
  assert.equal(table.columns[1].id, contract.column_id);
  assert.equal(table.columns[1].name, contract.new_column_name);
  const header = workbook.readRange(
    "Data",
    contract.expected_header_address,
    contract.expected_header_address,
  ).cells[0];
  assert.equal(header.sourceValue.kind, "text");
  assert.equal(header.sourceValue.value, contract.new_column_name);
  const formula = workbook.readRange("Data", "E1", "E1").cells[0].formula;
  assert.equal(formula, "=SUM(Orders[Gross Amount])");
  const emptyTable = tables.find(
    (candidate) => candidate.id === contract.empty_table_id,
  );
  assert.ok(emptyTable);
  assert.equal(emptyTable.name, contract.empty_table_name);
  assert.equal(emptyTable.range, contract.empty_table_range);
  assert.equal(
    workbook.inspectDefinedName(contract.empty_defined_name).result.kind,
    "emptyReference",
  );
}

main().catch((error) => {
  process.stderr.write(`${error.stack ?? error}\n`);
  process.exitCode = 1;
});
