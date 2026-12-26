// Written from the standard library's table by `FSR_WRITE_FACADES=1 cargo nextest run -p snapfire_fsr_lower --test facades`. Do not edit.
import { t as t_, rich as rich_ } from "../std.js";
export type { Messages, MessageKey, TextKey, MessageArgs, MessageTags, MessagePiece, Rich, Wrapped } from "../std.js";

/** The message under `key` in the document's locale, filled with `args`. A message is ICU MessageFormat in the locale's catalog: `{name}`, a plural, a select and a number, a date or a time written for the locale. A key the catalog lacks answers as itself and an argument that is absent stays as written, `{name}`. A message that holds a tag is read with `rich`. Under `fsr test` the runner answers with the Rust half. Runs in a server render and in the browser. */
export const t: typeof t_ = t_;

/** The message under `key` filled with `args`, each tag replaced by what its function in `tags` makes of what the tag wraps: `rich("about.lead", { name }, { b: (children, key) => <b key={key}>{children}</b> })`. A function is handed its place among its siblings as `key`, which a React element takes as its key. The answer is a list a component renders as its children. A tag `tags` has no function for is written as what it wraps. A key the catalog lacks answers as itself. Under `fsr test` the runner answers with the Rust half's pieces. Called with no `tags` it answers the pieces themselves, which a Vue or a Svelte template walks with its own loop. Runs in a server render and in the browser. */
export const rich: typeof rich_ = rich_;
