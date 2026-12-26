/** A message as the build compiled it and the routine that fills it. The build reads each catalog's ICU MessageFormat, so nothing here parses one. */
/** Text alone or the message's parts in order. */
export type Message = string | Part[];
export type Cases = {
    [key: string]: Message;
};
/** Text or a list that starts with one letter: an argument, a number with its `Intl.NumberFormat` options, a date or a time (`c`) with its style, a plural or an ordinal (`o`) with its offset and cases, a select, the plural's number and a tag. */
export type Part = string | ["a", string] | ["n", string, Intl.NumberFormatOptions] | ["d" | "c", string, "short" | "medium" | "long" | "full"] | ["p" | "o", string, number, Cases] | ["s", string, Cases] | ["#"] | ["t", string, Message];
/** A piece of a filled message: text or a tag with what it wraps. */
export type Piece = string | {
    tag: string;
    children: Piece[];
};
export type Args = {
    [name: string]: unknown;
};
/** `message` with `args` filled in under `locale`, a BCP 47 tag. An argument that is absent or of the wrong kind is written `{name}`. A date and a time are written in UTC, as the server writes them. */
export declare function fill(message: Message, args: Args | undefined, locale: string): Piece[];
/** The name of the first tag among `pieces`, or null when they are text alone. */
export declare function firstTag(pieces: Piece[]): string | null;
