# Security policy

## Supported versions

Only the latest published release receives security fixes. A fix ships in a new release of the
crates, the Python and Node.js packages and the MCP server together.

## Reporting a vulnerability

Do not report vulnerabilities in public issues, pull requests or discussions.

Report them privately through
[GitHub private vulnerability reporting](https://github.com/emulette/cellrune/security/advisories/new),
or by email to emu@muzium.kr. Include:

- the affected package and version, OS and architecture;
- what an attacker controls and what they gain;
- a minimal reproduction, and the output or crash you see. A workbook is the most useful one; remove
  anything confidential from it first. If you cannot share it, name the package parts and the
  formula involved.

The maintainer aims to acknowledge a report within 7 days and keeps you informed as it is
investigated and fixed. Once a fix is released, the vulnerability is published as a GitHub security
advisory, and submitted to the RustSec advisory database where it applies, crediting you unless you
prefer otherwise. Please keep the report private until then.

## Scope

CellRune reads workbooks that may be hostile. In scope:

- Memory corruption, a panic, or a calculation or read that does not end, reached through the public
  API with a crafted file or formula.
- Resource use that exceeds the configured `ReadLimits`, `CalculationLimits` or `WriteLimits`, such
  as decompression amplification or unbounded allocation.
- A read or write by the MCP server outside the directory it was given.
- A write that destroys a destination the write options say is kept.
- The release workflow or the published packages, such as a way to publish code that is not in the
  tagged revision.

Out of scope:

- Results that differ from Excel without a safety impact. Report them as ordinary issues.
- Workbook content that the calling application then trusts. Cell text, sheet names and defined
  names are returned as they are in the file, including through the MCP server; an application that
  treats them as instructions or markup must check them.
- Limits the caller raised above the defaults.
- Vulnerabilities in dependencies with no CellRune-specific impact. Report them upstream or to
  RustSec.
