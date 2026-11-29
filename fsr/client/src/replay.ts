/** The browser's `Intl` with the server's answers: a call the server made while it rendered a hydrating island answers with the server's result, so the island's first render writes the markup the server wrote whatever locale data this browser holds. Any other call computes with the browser's own `Intl`. The build routes an application's `Intl` calls, `toLocaleString`, `toLocaleDateString`, `toLocaleTimeString` and `localeCompare` through here. */

/** What every recorded call's key starts with in an island's hoisted values. */
const PREFIX = "$i";

const held = new Map<string, unknown>();

/** Holds the recorded calls among `hoisted`, an island's hoisted values as the server wrote them under `$h`. */
export function holdCalls(hoisted: unknown): void {
  if (hoisted === null || typeof hoisted !== "object") return;
  const table = hoisted as { [key: string]: unknown };
  for (const key of Object.keys(table)) {
    if (key.startsWith(PREFIX)) held.set(key, table[key]);
  }
}

/** The key `call`, `[form, locales, options, ...inputs]`, is recorded under: JSON with an object's keys sorted, `undefined` left out of an object and `null` elsewhere, a number or a bigint as `String` writes it and a date as its milliseconds. The server writes the same key from the same call. */
export function callKey(call: readonly unknown[]): string {
  return PREFIX + written(call);
}

function written(v: unknown): string {
  if (v === null || v === undefined) return "null";
  if (typeof v === "boolean") return v ? "true" : "false";
  if (typeof v === "number" || typeof v === "bigint") return String(v);
  if (typeof v === "string") return JSON.stringify(v);
  if (v instanceof Date) return String(v.getTime());
  if (Array.isArray(v)) return "[" + v.map(written).join(",") + "]";
  if (typeof v === "object" && Object.getPrototypeOf(v) === Object.prototype) {
    const o = v as { [key: string]: unknown };
    const keys = Object.keys(o)
      .filter((k) => o[k] !== undefined)
      .sort();
    return "{" + keys.map((k) => JSON.stringify(k) + ":" + written(o[k])).join(",") + "}";
  }
  return "null";
}

function copied<T>(v: T): T {
  if (Array.isArray(v)) return v.map(copied) as T;
  if (v !== null && typeof v === "object") {
    const out: { [key: string]: unknown } = {};
    for (const key of Object.keys(v)) out[key] = copied((v as { [key: string]: unknown })[key]);
    return out as T;
  }
  return v;
}

/** The server's answer to `call` when it recorded one, else `compute()`. */
export function answered<T>(call: readonly unknown[], compute: () => T): T {
  if (held.size === 0) return compute();
  const key = callKey(call);
  return held.has(key) ? copied(held.get(key) as T) : compute();
}

type Constructor = new (...args: unknown[]) => object;

/** The methods each formatter answers through `answered`; those in `bound` are getters that give a bound function, as `format` and `compare` are. */
const FORMATTERS: { [name: string]: { methods: string[]; bound: string[]; callable: boolean } } = {
  NumberFormat: { methods: ["formatToParts", "formatRange", "formatRangeToParts"], bound: ["format"], callable: true },
  DateTimeFormat: { methods: ["formatToParts", "formatRange", "formatRangeToParts"], bound: ["format"], callable: true },
  Collator: { methods: [], bound: ["compare"], callable: true },
  PluralRules: { methods: ["select", "selectRange"], bound: [], callable: false },
  ListFormat: { methods: ["format", "formatToParts"], bound: [], callable: false },
  RelativeTimeFormat: { methods: ["format", "formatToParts"], bound: [], callable: false },
  DisplayNames: { methods: ["of"], bound: [], callable: false },
  DurationFormat: { methods: ["format", "formatToParts"], bound: [], callable: false },
};

const made = new WeakMap<object, readonly [unknown, unknown]>();
const boundFns = new WeakMap<object, Map<string, (...args: unknown[]) => unknown>>();

function replayed(name: string, real: Constructor): Constructor {
  const { methods, bound, callable } = FORMATTERS[name];
  class Replayed extends real {
    constructor(...args: unknown[]) {
      super(...args);
      made.set(this, [args[0], args[1]]);
    }
  }
  const proto = Replayed.prototype as unknown as { [key: string]: unknown };
  const own = real.prototype as unknown as { [key: string]: (...args: unknown[]) => unknown };
  for (const method of methods) {
    if (typeof own[method] !== "function") continue;
    proto[method] = function (this: object, ...args: unknown[]): unknown {
      const [locales, options] = made.get(this) ?? [undefined, undefined];
      return answered([`${name}#${method}`, locales, options, ...args], () => own[method].apply(this, args));
    };
  }
  for (const method of bound) {
    const getter = Object.getOwnPropertyDescriptor(real.prototype, method)?.get;
    if (!getter) continue;
    Object.defineProperty(proto, method, {
      configurable: true,
      get(this: object) {
        let fns = boundFns.get(this);
        if (!fns) boundFns.set(this, (fns = new Map()));
        let fn = fns.get(method);
        if (!fn) {
          const realFn = getter.call(this) as (...args: unknown[]) => unknown;
          const [locales, options] = made.get(this) ?? [undefined, undefined];
          fn = (...args: unknown[]) => answered([`${name}#${method}`, locales, options, ...args], () => realFn(...args));
          fns.set(method, fn);
        }
        return fn;
      },
    });
  }
  if (!callable) return Replayed;
  return new Proxy(Replayed, { apply: (target, _this, args: unknown[]) => new target(...args) });
}

const wrapped = new Map<string, Constructor | undefined>();

function formatter(name: string): Constructor | undefined {
  if (!wrapped.has(name)) {
    const real = (globalThis.Intl as unknown as { [key: string]: Constructor | undefined } | undefined)?.[name];
    wrapped.set(name, real === undefined ? undefined : replayed(name, real));
  }
  return wrapped.get(name);
}

/** `Intl` with each formatter's results answered through `answered`; every other member is the browser's own. */
export const Intl: typeof globalThis.Intl = new Proxy({} as typeof globalThis.Intl, {
  get: (_, key) => (typeof key === "string" && key in FORMATTERS ? formatter(key) : Reflect.get(globalThis.Intl, key)),
  has: (_, key) => Reflect.has(globalThis.Intl, key),
});

type Localed = { toLocaleString(...args: unknown[]): string; toLocaleDateString(...args: unknown[]): string; toLocaleTimeString(...args: unknown[]): string };

/** `target.toLocaleString(...args)`: a number's, a bigint's and a date's answered through `answered`, an array's from its items' joined by commas. */
export function toLocaleString(target: unknown, ...args: unknown[]): string {
  if (typeof target === "number" || typeof target === "bigint") return answered(["Number#toLocaleString", args[0], args[1], target], () => (target as unknown as Localed).toLocaleString(...args));
  if (target instanceof Date) return answered(["Date#toLocaleString", args[0], args[1], target], () => (target as unknown as Localed).toLocaleString(...args));
  if (Array.isArray(target)) return target.map((item: unknown) => (item === null || item === undefined ? "" : toLocaleString(item, ...args))).join(",");
  return (target as Localed).toLocaleString(...args);
}

/** `target.toLocaleDateString(...args)`, a date's answered through `answered`. */
export function toLocaleDateString(target: unknown, ...args: unknown[]): string {
  if (target instanceof Date) return answered(["Date#toLocaleDateString", args[0], args[1], target], () => (target as unknown as Localed).toLocaleDateString(...args));
  return (target as Localed).toLocaleDateString(...args);
}

/** `target.toLocaleTimeString(...args)`, a date's answered through `answered`. */
export function toLocaleTimeString(target: unknown, ...args: unknown[]): string {
  if (target instanceof Date) return answered(["Date#toLocaleTimeString", args[0], args[1], target], () => (target as unknown as Localed).toLocaleTimeString(...args));
  return (target as Localed).toLocaleTimeString(...args);
}

/** `target.localeCompare(other, ...args)`, a string's answered through `answered`. */
export function localeCompare(target: unknown, other: unknown, ...args: unknown[]): number {
  const compare = (target as { localeCompare(...args: unknown[]): number }).localeCompare;
  if (typeof target === "string") return answered(["String#localeCompare", args[0], args[1], target, other], () => compare.call(target, other, ...args));
  return compare.call(target, other, ...args);
}
