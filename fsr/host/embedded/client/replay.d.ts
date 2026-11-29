/** Holds the recorded calls among `hoisted`, an island's hoisted values as the server wrote them under `$h`. */
export declare function holdCalls(hoisted: unknown): void;
/** The key `call`, `[form, locales, options, ...inputs]`, is recorded under: JSON with an object's keys sorted, `undefined` left out of an object and `null` elsewhere, a number or a bigint as `String` writes it and a date as its milliseconds. The server writes the same key from the same call. */
export declare function callKey(call: readonly unknown[]): string;
/** The server's answer to `call` when it recorded one, else `compute()`. */
export declare function answered<T>(call: readonly unknown[], compute: () => T): T;
/** `Intl` with each formatter's results answered through `answered`; every other member is the browser's own. */
export declare const Intl: typeof globalThis.Intl;
/** `target.toLocaleString(...args)`: a number's, a bigint's and a date's answered through `answered`, an array's from its items' joined by commas. */
export declare function toLocaleString(target: unknown, ...args: unknown[]): string;
/** `target.toLocaleDateString(...args)`, a date's answered through `answered`. */
export declare function toLocaleDateString(target: unknown, ...args: unknown[]): string;
/** `target.toLocaleTimeString(...args)`, a date's answered through `answered`. */
export declare function toLocaleTimeString(target: unknown, ...args: unknown[]): string;
/** `target.localeCompare(other, ...args)`, a string's answered through `answered`. */
export declare function localeCompare(target: unknown, other: unknown, ...args: unknown[]): number;
