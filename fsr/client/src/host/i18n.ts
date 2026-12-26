// Written from the standard library's table by `FSR_WRITE_FACADES=1 cargo nextest run -p snapfire_fsr_lower --test facades`. Do not edit.
import { t as translate } from "../std.js";

/** The message under `key` in the document's locale, filled with `args`. A message is ICU MessageFormat in the locale's catalog: `{name}`, a plural, a select and a number, a date or a time written for the locale. A key the catalog lacks answers as itself and an argument that is absent stays as written, `{name}`. A message that holds a tag is read with `rich`. Under `fsr test` the runner answers with the Rust half. Runs in a server render and in the browser. */
export const t: typeof translate = translate;
