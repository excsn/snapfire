// Written from the standard library's table by `FSR_WRITE_FACADES=1 cargo nextest run -p snapfire_fsr_lower --test facades`. Do not edit.
import { time } from "../std.js";
/** `when` in UTC with `YYYY`, `MM`, `DD`, `HH`, `mm`, `ss` and `SSS` replaced and every other character kept. Runs in a server render and in the browser. */
export declare const format: typeof time.format;
/** The instant `amount` units after `when`. Runs in a server render and in the browser. */
export declare const add: typeof time.add;
/** `later` minus `earlier` in units, fractional. Runs in a server render and in the browser. */
export declare const diff: typeof time.diff;
/** `YYYY-MM-DD`, optionally `THH:MM`, `:SS`, `.fff` and `Z` or `±HH:MM`, as milliseconds since the epoch; a date alone or a bare time is UTC. `null` for anything else. Runs in a server render and in the browser. */
export declare const parse: typeof time.parse;
/** The minutes the instant `when` is behind UTC in the zone of the machine that runs the body, as `new Date(when).getTimezoneOffset()` answers; `NaN` for an invalid instant. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export declare const localOffset: typeof time.localOffset;
