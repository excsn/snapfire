/** A message as the build compiled it and the routine that fills it. The build reads each catalog's ICU MessageFormat, so nothing here parses one. */

/** Text alone or the message's parts in order. */
export type Message = string | Part[];

export type Cases = { [key: string]: Message };

/** Text or a list that starts with one letter: an argument, a number with its `Intl.NumberFormat` options, a date or a time (`c`) with its style, a plural or an ordinal (`o`) with its offset and cases, a select, the plural's number and a tag. */
export type Part =
  | string
  | ["a", string]
  | ["n", string, Intl.NumberFormatOptions]
  | ["d" | "c", string, "short" | "medium" | "long" | "full"]
  | ["p" | "o", string, number, Cases]
  | ["s", string, Cases]
  | ["#"]
  | ["t", string, Message];

/** A piece of a filled message: text or a tag with what it wraps. */
export type Piece = string | { tag: string; children: Piece[] };

export type Args = { [name: string]: unknown };

const made = new Map<string, unknown>();

function formatter<T>(key: string, make: () => T): T {
  let held = made.get(key) as T | undefined;
  if (held === undefined) {
    if (made.size >= 64) made.clear();
    held = make();
    made.set(key, held);
  }
  return held;
}

function numbers(locale: string, options: Intl.NumberFormatOptions): Intl.NumberFormat {
  return formatter(`n ${locale} ${JSON.stringify(options)}`, () => new Intl.NumberFormat(locale, options));
}

function dates(locale: string, options: Intl.DateTimeFormatOptions): Intl.DateTimeFormat {
  return formatter(`d ${locale} ${JSON.stringify(options)}`, () => new Intl.DateTimeFormat(locale, { ...options, timeZone: "UTC" }));
}

function categories(locale: string, ordinal: boolean): Intl.PluralRules {
  return formatter(`p ${locale} ${ordinal}`, () => new Intl.PluralRules(locale, { type: ordinal ? "ordinal" : "cardinal" }));
}

function numeric(value: unknown): number | null {
  if (typeof value === "number") return value;
  return typeof value === "bigint" ? Number(value) : null;
}

function instant(value: unknown): Date | null {
  const date = value instanceof Date ? value : typeof value === "number" || typeof value === "string" ? new Date(value) : null;
  return date !== null && !Number.isNaN(date.getTime()) ? date : null;
}

function chosen(cases: Cases, key: string): Message {
  if (Object.prototype.hasOwnProperty.call(cases, key)) return cases[key]!;
  return Object.prototype.hasOwnProperty.call(cases, "other") ? cases.other! : "";
}

function write(out: Piece[], text: string): void {
  if (text === "") return;
  const last = out.length - 1;
  if (typeof out[last] === "string") out[last] = (out[last] as string) + text;
  else out.push(text);
}

function walk(message: Message, args: Args, locale: string, pound: string, out: Piece[]): void {
  if (typeof message === "string") return write(out, message);
  for (const part of message) {
    if (typeof part === "string") {
      write(out, part);
      continue;
    }
    if (part[0] === "#") {
      write(out, pound);
      continue;
    }
    const name = part[1];
    const value = args[name];
    const unfilled = `{${name}}`;
    switch (part[0]) {
      case "a":
        write(out, value === undefined || value === null || typeof value === "object" ? unfilled : String(value));
        break;
      case "n": {
        const n = numeric(value);
        write(out, n === null ? unfilled : numbers(locale, part[2]).format(n));
        break;
      }
      case "d":
      case "c": {
        const at = instant(value);
        write(out, at === null ? unfilled : dates(locale, part[0] === "d" ? { dateStyle: part[2] } : { timeStyle: part[2] }).format(at));
        break;
      }
      case "p":
      case "o": {
        const n = numeric(value);
        if (n === null) {
          walk(chosen(part[3], "other"), args, locale, unfilled, out);
          break;
        }
        const exact = `=${n}`;
        const key = Object.prototype.hasOwnProperty.call(part[3], exact) ? exact : categories(locale, part[0] === "o").select(n - part[2]);
        walk(chosen(part[3], key), args, locale, numbers(locale, {}).format(n - part[2]), out);
        break;
      }
      case "s":
        walk(chosen(part[2], value === undefined || value === null ? "other" : String(value)), args, locale, pound, out);
        break;
      case "t": {
        const children: Piece[] = [];
        walk(part[2], args, locale, pound, children);
        out.push({ tag: name, children });
        break;
      }
    }
  }
}

/** `message` with `args` filled in under `locale`, a BCP 47 tag. An argument that is absent or of the wrong kind is written `{name}`. A date and a time are written in UTC, as the server writes them. */
export function fill(message: Message, args: Args | undefined, locale: string): Piece[] {
  const out: Piece[] = [];
  walk(message, args ?? {}, locale, "#", out);
  return out;
}

/** The name of the first tag among `pieces`, or null when they are text alone. */
export function firstTag(pieces: Piece[]): string | null {
  for (const piece of pieces) if (typeof piece !== "string") return piece.tag;
  return null;
}
