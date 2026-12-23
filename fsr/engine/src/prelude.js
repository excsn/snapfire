let now = 0;
let until = 0;
let seq = 0;
// The test a timer was scheduled under; 0 while the modules load.
let test = 0;
const timers = [];
const idlers = [];
const pending = new Map();

function schedule(fn, ms, args, repeat) {
  const id = ++seq;
  const delay = Math.max(0, Number(ms) || 0);
  const entry = { id, seq: id, due: now + delay, fn, args, repeat: repeat ? delay : null, test };
  timers.push(entry);
  return id;
}

function cancel(id) {
  const i = timers.findIndex((t) => t.id === id);
  if (i >= 0) timers.splice(i, 1);
}

globalThis.setTimeout = (fn, ms, ...args) => schedule(fn, ms, args, false);
globalThis.setInterval = (fn, ms, ...args) => schedule(fn, ms, args, true);
globalThis.setImmediate = (fn, ...args) => schedule(fn, 0, args, false);
globalThis.clearTimeout = cancel;
globalThis.clearInterval = cancel;
globalThis.clearImmediate = cancel;
if (typeof globalThis.queueMicrotask !== "function") {
  globalThis.queueMicrotask = (fn) => {
    Promise.resolve().then(fn);
  };
}
globalThis.performance = { now: () => now, timeOrigin: 0 };
{
  const RealDate = Date;
  const ClockDate = function Date(...args) {
    if (!new.target) return new RealDate(now).toString();
    return Reflect.construct(RealDate, args.length === 0 ? [now] : args, new.target);
  };
  Object.setPrototypeOf(ClockDate, RealDate);
  Object.defineProperty(ClockDate, "prototype", { value: RealDate.prototype });
  Object.defineProperty(ClockDate, "length", { value: 7 });
  ClockDate.now = () => now;
  Object.defineProperty(RealDate.prototype, "constructor", { value: ClockDate, writable: true, configurable: true });
  globalThis.Date = ClockDate;
}

function format(args) {
  if (typeof args[0] !== "string" || !/%[sdifoOc]/.test(args[0])) return args.map(text).join(" ");
  let i = 1;
  const head = args[0].replace(/%([sdifoOc])/g, (m, kind) => {
    if (i >= args.length) return m;
    const value = args[i++];
    return kind === "c" ? "" : text(value);
  });
  return [head, ...args.slice(i).map(text)].join(" ");
}

function text(value) {
  if (typeof value === "string") return value;
  if (value instanceof Error) return `${value.name}: ${value.message}${value.stack ? `\n${value.stack}` : ""}`;
  if (typeof value === "bigint") return `${value}n`;
  try {
    return typeof value === "object" && value !== null ? JSON.stringify(value) : String(value);
  } catch {
    return String(value);
  }
}

globalThis.console = {
  log: (...a) => __sf_log("log", format(a)),
  info: (...a) => __sf_log("info", format(a)),
  debug: (...a) => __sf_log("debug", format(a)),
  warn: (...a) => __sf_log("warn", format(a)),
  error: (...a) => __sf_log("error", format(a)),
  trace: (...a) => __sf_log("log", format(a)),
  group: () => {},
  groupEnd: () => {},
  groupCollapsed: () => {},
  table: (a) => __sf_log("log", text(a)),
  assert: (ok, ...a) => {
    if (!ok) __sf_log("error", format(a));
  },
};

/** A browser's `Headers`: names case-insensitive, iterable as `[name, value]` pairs with the names lower-cased. */
class Headers {
  constructor(init) {
    this.map = new Map();
    if (!init) return;
    const pairs = init instanceof Headers || Array.isArray(init) ? init : Object.entries(init);
    for (const [k, v] of pairs) this.append(k, v);
  }
  append(name, value) {
    const k = String(name).toLowerCase();
    this.map.set(k, this.map.has(k) ? `${this.map.get(k)}, ${value}` : String(value));
  }
  set(name, value) {
    this.map.set(String(name).toLowerCase(), String(value));
  }
  get(name) {
    return this.map.get(String(name).toLowerCase()) ?? null;
  }
  has(name) {
    return this.map.has(String(name).toLowerCase());
  }
  delete(name) {
    this.map.delete(String(name).toLowerCase());
  }
  forEach(fn) {
    for (const [k, v] of this.map) fn(v, k, this);
  }
  entries() {
    return this.map.entries();
  }
  keys() {
    return this.map.keys();
  }
  values() {
    return this.map.values();
  }
  [Symbol.iterator]() {
    return this.map.entries();
  }
}
if (typeof globalThis.Headers !== "function") globalThis.Headers = Headers;

let boundaries = 0;

/** A `FormData` as the `multipart/form-data` body a browser sends for it, and the content type naming its boundary. A name has its quote and line breaks percent-encoded, as the HTML standard writes them. */
function multipart(form) {
  boundaries += 1;
  const boundary = `----sf-form-data-${boundaries}`;
  const quoted = (name) => String(name).replace(/"/g, "%22").replace(/\r/g, "%0D").replace(/\n/g, "%0A");
  let body = "";
  for (const [name, value] of form.entries()) body += `--${boundary}\r\ncontent-disposition: form-data; name="${quoted(name)}"\r\n\r\n${value}\r\n`;
  return [`${body}--${boundary}--\r\n`, `multipart/form-data; boundary=${boundary}`];
}

globalThis.fetch = (url, init = {}) =>
  new Promise((resolve, reject) => {
    const sent = new Headers(init.headers);
    let body = init.body === undefined || init.body === null ? null : String(init.body);
    if (typeof globalThis.FormData === "function" && init.body instanceof globalThis.FormData) {
      const [encoded, type] = multipart(init.body);
      body = encoded;
      if (!sent.has("content-type")) sent.set("content-type", type);
    }
    const headers = [];
    for (const [k, v] of sent) headers.push(k, v);
    const id = __sf_fetch(String(url), String(init.method || "GET").toUpperCase(), body, headers);
    pending.set(id, { resolve, reject });
  });

globalThis.__sf_complete = (id, status, body, headers) => {
  const p = pending.get(id);
  pending.delete(id);
  if (!p) return;
  const flat = headers || [];
  const pairs = [];
  for (let i = 0; i + 1 < flat.length; i += 2) pairs.push([flat[i], flat[i + 1]]);
  p.resolve({
    ok: status < 400,
    status,
    statusText: "",
    headers: new Headers(pairs),
    json: async () => JSON.parse(body),
    text: async () => body,
  });
};

globalThis.__sf_begin_test = () => {
  test = seq + 1;
  for (const t of timers) t.due = Math.max(0, t.due - now);
  now = 0;
  until = 0;
};

globalThis.__sf_end_test = () => {
  test = 0;
};

globalThis.__sf_tick = () => {
  const end = Math.max(now, until);
  timers.sort((a, b) => a.due - b.due || a.seq - b.seq);
  if (timers.length === 0 || timers[0].due > end) {
    now = end;
    return false;
  }
  const t = timers.shift();
  if (t.due > now) now = t.due;
  if (t.repeat !== null) {
    t.due = now + t.repeat;
    t.seq = ++seq;
    timers.push(t);
  }
  if (t.test === 0 || t.test === test) {
    t.fn(...t.args);
    return true;
  }
  try {
    t.fn(...t.args);
  } catch (error) {
    console.warn(`a timer an earlier test set threw: ${error && error.stack ? error.stack : error}`);
  }
  return true;
};

globalThis.__sf_flush_idle = () => {
  if (idlers.length === 0) return false;
  for (const r of idlers.splice(0)) r();
  return true;
};

globalThis.__sf_natives = {};
globalThis.__sf_native = (name, args) => {
  const f = globalThis.__sf_natives[name];
  if (typeof f !== "function") throw new Error(`${name} has no browser half here; a body pair's Rust half does not run under fsr test, so a spec installs a stand-in with native("${name}", f)`);
  const out = f(...JSON.parse(args));
  return JSON.stringify(out === undefined ? null : out, (_, v) => (typeof v === "bigint" ? Number(v) : v));
};

globalThis.__sf = {
  ctx: (spec) => __sf_ctx(spec),
  use: (id) => __sf_use(id),
  session: (id) => __sf_session(id),
  locale: (id) => __sf_locale(id),
  calls: (id) => __sf_calls(id),
  render: (module, props) => __sf_render(module, props),
  ext: (name, args, locale) => __sf_ext(name, args, locale),
  idle: () => new Promise((r) => idlers.push(r)),
  advance: (ms) => {
    until = Math.max(now, until) + Math.max(0, Number(ms) || 0);
    return new Promise((r) => idlers.push(r));
  },
};

// QuickJS has no Temporal. Each type answers through snapfire_time, the Rust the server runs Temporal with, over the `temporal` extension. `Temporal.Now` reads this harness's clock.
if (typeof globalThis.Temporal === "undefined") {
  const KIND = Symbol("Temporal type");
  const TEXT = Symbol("Temporal text");
  const METHODS = new Set(["add", "subtract", "until", "since", "with", "withPlainTime", "withTimeZone", "round", "equals", "total", "negated", "abs", "startOfDay", "toInstant", "toPlainDate", "toPlainTime", "toPlainDateTime", "toZonedDateTime", "toZonedDateTimeISO"]);
  const types = {};
  const encode = (v) => {
    if (v === undefined) return { $: "undef" };
    if (typeof v === "bigint") return { $: "i", v: String(v) };
    if (v !== null && typeof v === "object" && v[KIND]) return { $: "var", t: "$temporal", p: [v[KIND], v[TEXT]] };
    if (Array.isArray(v)) return v.map(encode);
    if (v !== null && typeof v === "object") {
      const out = {};
      for (const [k, x] of Object.entries(v)) if (x !== undefined) out[k] = encode(x);
      return out;
    }
    return v;
  };
  const decode = (w) => {
    if (w === null || typeof w !== "object") return w;
    if (Array.isArray(w)) return w.map(decode);
    if (w.$ === "var" && w.t === "$temporal") return make(w.p[0], w.p[1]);
    if (w.$ === "f") return w.v === "nan" ? NaN : w.v === "inf" ? Infinity : w.v === "-inf" ? -Infinity : w.v;
    if (w.$ === "i") return BigInt(w.v);
    if (w.$ === "undef") return undefined;
    return w;
  };
  const call = (name, args) => {
    while (args.length > 0 && args[args.length - 1] === undefined) args.pop();
    let answered;
    try {
      answered = __sf_ext(name, JSON.stringify(args.map(encode)), "en-US");
    } catch (e) {
      const message = String((e && e.message) || e);
      if (message.startsWith("RangeError: ")) throw new RangeError(message.slice(12));
      if (message.startsWith("TypeError: ")) throw new TypeError(message.slice(11));
      throw e;
    }
    return decode(JSON.parse(answered));
  };
  const handler = {
    get(target, prop) {
      if (typeof prop === "symbol") return target[prop];
      if (prop === "constructor") return types[target[KIND]];
      if (prop === "then") return undefined;
      if (prop === "toString") return (options) => (options === undefined ? target[TEXT] : call("temporal.call", [target, "toString", options]));
      if (prop === "toJSON") return () => target[TEXT];
      if (prop === "toLocaleString") return () => target[TEXT];
      if (prop === "valueOf") return () => {
        throw new TypeError(`Temporal.${target[KIND]} can't be converted to a primitive; use compare`);
      };
      if (METHODS.has(prop)) return (...args) => call("temporal.call", [target, prop, ...args]);
      return call("temporal.get", [target, prop]);
    },
  };
  const make = (kind, text) => {
    const target = Object.create(types[kind].prototype);
    target[KIND] = kind;
    target[TEXT] = text;
    return new Proxy(target, handler);
  };
  for (const kind of ["Instant", "PlainDate", "PlainTime", "PlainDateTime", "ZonedDateTime", "Duration"]) {
    const Type = function (...args) {
      if (!new.target) throw new TypeError(`Temporal.${kind} must be called with new`);
      return call("temporal.new", [kind, ...args]);
    };
    Object.defineProperty(Type.prototype, Symbol.toStringTag, { value: `Temporal.${kind}` });
    for (const name of ["from", "compare", "fromEpochMilliseconds", "fromEpochNanoseconds"]) {
      Type[name] = (...args) => call("temporal.static", [kind, name, ...args]);
    }
    types[kind] = Type;
  }
  const instant = () => types.Instant.fromEpochMilliseconds(Date.now());
  const zone = (timeZone) => timeZone ?? call("temporal.now", ["timeZoneId"]);
  globalThis.Temporal = {
    ...types,
    Now: {
      instant,
      timeZoneId: () => zone(undefined),
      zonedDateTimeISO: (timeZone) => instant().toZonedDateTimeISO(zone(timeZone)),
      plainDateISO: (timeZone) => instant().toZonedDateTimeISO(zone(timeZone)).toPlainDate(),
      plainTimeISO: (timeZone) => instant().toZonedDateTimeISO(zone(timeZone)).toPlainTime(),
      plainDateTimeISO: (timeZone) => instant().toZonedDateTimeISO(zone(timeZone)).toPlainDateTime(),
    },
  };
}

// QuickJS has no Intl. Each form the build lowers answers through the same Rust the server formats with. An option the server does not read throws.
if (typeof globalThis.Intl === "undefined") {
  const documentLocale = () => (typeof document !== "undefined" && (document.documentElement.getAttribute("data-sf-locale") || document.documentElement.getAttribute("lang"))) || "en-US";
  const pick = (locales) => (Array.isArray(locales) ? locales[0] : locales) ?? undefined;
  const answer = (name, args, locale) => JSON.parse(__sf_ext(name, JSON.stringify(args, (_, v) => (typeof v === "bigint" ? Number(v) : v === undefined ? null : v)), locale ?? documentLocale()));
  const read = (formatter, options, allowed) => {
    const out = {};
    for (const [key, value] of Object.entries(options ?? {})) {
      if (value === undefined) continue;
      if (!(key in allowed)) throw new RangeError(`the Intl.${formatter} option \`${key}\` is not read under fsr test, as the server does not read it`);
      if (allowed[key].length && typeof value === "string" && !allowed[key].includes(value)) throw new RangeError(`\`${key}: "${value}"\` in Intl.${formatter} is not read under fsr test, as the server does not read it`);
      out[key] = value;
    }
    return out;
  };
  const instant = (when) => (when === undefined ? Date.now() : when instanceof Date ? when.getTime() : Number(when));
  class NumberFormat {
    constructor(locales, options) {
      this.locale = pick(locales);
      const given = options ?? {};
      this.options = given.style === "currency" ? read("NumberFormat", given, { style: [], currency: [], currencyDisplay: ["symbol", "code", "narrowSymbol"], minimumFractionDigits: [], maximumFractionDigits: [] }) : read("NumberFormat", given, { style: ["decimal", "percent"], minimumFractionDigits: [], maximumFractionDigits: [], minimumIntegerDigits: [], useGrouping: ["auto", "always", "min2"], signDisplay: ["auto", "always", "exceptZero", "negative", "never"] });
    }
    format(n) {
      const { style, currency, currencyDisplay, ...rest } = this.options;
      if (style === "currency") return answer("intl.currency", [n, currency, { ...rest, display: currencyDisplay ?? "symbol", locale: this.locale }], this.locale);
      return answer("intl.number", [n, { ...this.options, locale: this.locale }], this.locale);
    }
    resolvedOptions() {
      return { locale: this.locale ?? documentLocale(), ...this.options };
    }
  }
  class DateTimeFormat {
    constructor(locales, options) {
      this.locale = pick(locales);
      const text = ["narrow", "short", "long"];
      const number = ["numeric", "2-digit"];
      const styles = ["short", "medium", "long", "full"];
      this.options = read("DateTimeFormat", options, { dateStyle: styles, timeStyle: styles, timeZone: [], weekday: text, era: text, year: number, month: [...number, ...text], day: number, hour: number, minute: number, second: number, fractionalSecondDigits: [], timeZoneName: ["short", "long", "shortOffset", "longOffset"], hour12: [], hourCycle: ["h11", "h12", "h23"] });
    }
    format(when) {
      const { dateStyle, ...rest } = this.options;
      if (dateStyle === undefined && Object.keys(rest).filter((key) => key !== "timeZone").length === 0) throw new RangeError("Intl.DateTimeFormat without a dateStyle, a timeStyle or a part is not read under fsr test, as the server does not read it");
      const timed = ["timeStyle", "hour", "minute", "second", "fractionalSecondDigits", "timeZoneName"].some((key) => rest[key] !== undefined);
      if (timed && rest.timeZone === undefined) throw new RangeError("Intl.DateTimeFormat with a time of day formats in the viewer's time zone; the server reads it with a timeZone such as \"UTC\"");
      return answer("intl.date", [instant(when), { ...rest, style: dateStyle, locale: this.locale }], this.locale);
    }
    resolvedOptions() {
      return { locale: this.locale ?? documentLocale(), timeZone: "UTC", ...this.options };
    }
  }
  class ListFormat {
    constructor(locales, options) {
      this.locale = pick(locales);
      this.options = read("ListFormat", options, { type: ["conjunction", "disjunction", "unit"], style: ["long", "short", "narrow"] });
    }
    format(items) {
      return answer("intl.list", [Array.from(items), { ...this.options, locale: this.locale }], this.locale);
    }
  }
  class PluralRules {
    constructor(locales, options) {
      this.locale = pick(locales);
      this.options = read("PluralRules", options, { type: ["cardinal", "ordinal"] });
    }
    select(n) {
      return answer("intl.plural", [n, { ...this.options, locale: this.locale }], this.locale);
    }
  }
  class Collator {
    constructor(locales, options) {
      const locale = pick(locales);
      const given = read("Collator", options, { sensitivity: ["base", "accent", "case", "variant"], numeric: [], usage: ["sort"] });
      this.compare = (a, b) => answer("intl.compare", [String(a), String(b), { ...given, locale }], locale);
    }
  }
  class RelativeTimeFormat {
    constructor(locales, options) {
      this.locale = pick(locales);
      this.options = read("RelativeTimeFormat", options, { numeric: ["always", "auto"], style: ["long", "short", "narrow"] });
    }
    format(value, unit) {
      return answer("intl.relative", [value, unit, { ...this.options, locale: this.locale }], this.locale);
    }
  }
  // NumberFormat, DateTimeFormat and Collator may be called without `new`, as ECMA-402 allows.
  const callable = (Made) => {
    const f = function (locales, options) {
      return new Made(locales, options);
    };
    f.prototype = Made.prototype;
    return f;
  };
  globalThis.Intl = { NumberFormat: callable(NumberFormat), DateTimeFormat: callable(DateTimeFormat), ListFormat, PluralRules, Collator: callable(Collator), RelativeTimeFormat };
  Number.prototype.toLocaleString = function (locales, options) {
    return new NumberFormat(arguments.length === 0 ? "en-US" : locales, options).format(Number(this));
  };
  Date.prototype.toLocaleDateString = function (locales, options) {
    return new DateTimeFormat(locales, options).format(this);
  };
  String.prototype.localeCompare = function (other, locales, options) {
    return new Collator(locales, options).compare(String(this), other);
  };
}

// QuickJS writes a Date as text without its zone's name. These answer through the Rust a body runs.
{
  const local = (name, date) => (Number.isNaN(date.getTime()) ? "Invalid Date" : JSON.parse(__sf_ext(name, JSON.stringify([date.getTime()]), "en-US")));
  Date.prototype.toString = function () {
    return local("intl.dateTimeString", this);
  };
  Date.prototype.toTimeString = function () {
    return local("intl.timeString", this);
  };
}

globalThis.location = { href: "http://localhost/", origin: "http://localhost", protocol: "http:", host: "localhost", hostname: "localhost", port: "", pathname: "/", search: "", hash: "", reload() {}, assign(url) { globalThis.__sf_location(url); }, replace(url) { globalThis.__sf_location(url); } };
globalThis.__sf_location = (url) => {
  const u = new URL(String(url), location.href);
  Object.assign(location, { href: u.href, origin: u.origin, protocol: u.protocol, host: u.host, hostname: u.hostname, port: u.port, pathname: u.pathname, search: u.search, hash: u.hash });
};
globalThis.navigator = { userAgent: "fsr-test", language: "en" };
/** The session history: one entry per `pushState`, the ones after the current entry dropped by a push, as a browser keeps them. A step with `back`, `forward` or `go` moves the address and dispatches `popstate` once the calling task has finished. */
globalThis.history = {
  entries: [{ state: null, url: "http://localhost/" }],
  index: 0,
  get state() {
    return this.entries[this.index].state;
  },
  get length() {
    return this.entries.length;
  },
  pushState(state, _title, url) {
    if (url != null) globalThis.__sf_location(url);
    this.entries.splice(this.index + 1, this.entries.length, { state, url: location.href });
    this.index = this.entries.length - 1;
  },
  replaceState(state, _title, url) {
    if (url != null) globalThis.__sf_location(url);
    this.entries[this.index] = { state, url: location.href };
  },
  go(delta = 0) {
    const to = this.index + Number(delta);
    if (delta === 0 || to < 0 || to >= this.entries.length) return;
    this.index = to;
    globalThis.__sf_location(this.entries[to].url);
    const state = this.entries[to].state;
    setTimeout(() => {
      const event = new globalThis.Event("popstate");
      event.state = state;
      globalThis.document.dispatchEvent(event);
    }, 0);
  },
  back() {
    this.go(-1);
  },
  forward() {
    this.go(1);
  },
  /** A document just loaded starts a history of its own, at the address it was loaded from. */
  restart() {
    this.entries = [{ state: null, url: location.href }];
    this.index = 0;
  },
};
globalThis.CSS = { escape: (s) => String(s).replace(/([^\w-])/g, "\\$1") };
globalThis.requestAnimationFrame = (fn) => setTimeout(() => fn(now), 16);
globalThis.cancelAnimationFrame = cancel;
globalThis.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} });
globalThis.getComputedStyle = (el) => el.style ?? {};
globalThis.scrollX = 0;
globalThis.scrollY = 0;
globalThis.scrollTo = (x, y) => {
  const to = typeof x === "object" && x !== null ? x : { left: x, top: y };
  if (typeof to.left === "number") globalThis.scrollX = to.left;
  if (typeof to.top === "number") globalThis.scrollY = to.top;
};

/** The URL each `URLSearchParams` is the query of, which a change to the params writes back to, as a browser's `url.searchParams` does. */
const searchOwners = new WeakMap();

function touched(params) {
  const url = searchOwners.get(params);
  if (url) url.query = params.list.length > 0 ? `?${params}` : "";
}

class URLSearchParams {
  constructor(init = "") {
    this.list = [];
    if (typeof init === "string") {
      for (const pair of init.replace(/^\?/, "").split("&")) {
        if (!pair) continue;
        const eq = pair.indexOf("=");
        const k = eq < 0 ? pair : pair.slice(0, eq);
        const v = eq < 0 ? "" : pair.slice(eq + 1);
        this.list.push([decodeURIComponent(k.replace(/\+/g, " ")), decodeURIComponent(v.replace(/\+/g, " "))]);
      }
    } else if (init instanceof URLSearchParams) {
      this.list = init.list.map(([k, v]) => [k, v]);
    } else if (Array.isArray(init)) {
      this.list = init.map(([k, v]) => [String(k), String(v)]);
    } else if (init && typeof init === "object") {
      this.list = Object.entries(init).map(([k, v]) => [k, String(v)]);
    }
  }
  append(k, v) {
    this.list.push([String(k), String(v)]);
    touched(this);
  }
  delete(k) {
    this.list = this.list.filter(([n]) => n !== k);
    touched(this);
  }
  get(k) {
    const hit = this.list.find(([n]) => n === k);
    return hit ? hit[1] : null;
  }
  getAll(k) {
    return this.list.filter(([n]) => n === k).map(([, v]) => v);
  }
  has(k) {
    return this.list.some(([n]) => n === k);
  }
  set(k, v) {
    const i = this.list.findIndex(([n]) => n === k);
    if (i < 0) this.list.push([String(k), String(v)]);
    else {
      this.list[i] = [String(k), String(v)];
      this.list = this.list.filter(([n], j) => n !== k || j === i);
    }
    touched(this);
  }
  sort() {
    this.list.sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
    touched(this);
  }
  forEach(fn, self) {
    for (const [k, v] of this.list) fn.call(self, v, k, this);
  }
  keys() {
    return this.list.map(([k]) => k)[Symbol.iterator]();
  }
  values() {
    return this.list.map(([, v]) => v)[Symbol.iterator]();
  }
  entries() {
    return this.list.map(([k, v]) => [k, v])[Symbol.iterator]();
  }
  [Symbol.iterator]() {
    return this.entries();
  }
  get size() {
    return this.list.length;
  }
  toString() {
    return this.list.map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(v)}`).join("&");
  }
}

class URL {
  constructor(input, base) {
    const text = String(input);
    const absolute = /^[a-z][a-z0-9+.-]*:/i.exec(text);
    let source = text;
    if (!absolute) {
      if (base === undefined) throw new TypeError(`Invalid URL: ${text}`);
      const b = base instanceof URL ? base : new URL(String(base));
      if (text.startsWith("//")) source = `${b.protocol}${text}`;
      else if (text.startsWith("/")) source = `${b.origin}${text}`;
      else if (text.startsWith("?")) source = `${b.origin}${b.pathname}${text}`;
      else if (text.startsWith("#")) source = `${b.origin}${b.pathname}${b.search}${text}`;
      else {
        const dir = b.pathname.slice(0, b.pathname.lastIndexOf("/") + 1);
        source = `${b.origin}${dir}${text}`;
      }
    }
    const m = /^([a-z][a-z0-9+.-]*:)(?:\/\/(?:([^@/?#]*)@)?([^:/?#]*)(?::(\d+))?)?([^?#]*)(\?[^#]*)?(#.*)?$/i.exec(source);
    if (!m) throw new TypeError(`Invalid URL: ${text}`);
    this.protocol = m[1].toLowerCase();
    const auth = m[2] ? m[2].split(":") : ["", ""];
    this.username = auth[0] ?? "";
    this.password = auth[1] ?? "";
    this.hostname = (m[3] ?? "").toLowerCase();
    this.port = m[4] ?? "";
    const segments = [];
    for (const part of (m[5] || "/").split("/")) {
      if (part === "..") segments.pop();
      else if (part !== "." && (part !== "" || segments.length === 0)) segments.push(part);
    }
    let pathname = segments.join("/");
    if (!pathname.startsWith("/")) pathname = `/${pathname}`;
    if ((m[5] || "/").endsWith("/") && !pathname.endsWith("/")) pathname += "/";
    this.pathname = pathname;
    this.query = m[6] && m[6] !== "?" ? m[6] : "";
    this.hash = m[7] && m[7] !== "#" ? m[7] : "";
    this.searchParams = new URLSearchParams(this.query);
    searchOwners.set(this.searchParams, this);
  }
  get search() {
    return this.query;
  }
  set search(value) {
    const text = String(value).replace(/^\?/, "");
    this.query = text ? `?${text}` : "";
    this.searchParams.list = new URLSearchParams(text).list;
  }
  get host() {
    return this.port ? `${this.hostname}:${this.port}` : this.hostname;
  }
  get origin() {
    return `${this.protocol}//${this.host}`;
  }
  get href() {
    return `${this.origin}${this.pathname}${this.search}${this.hash}`;
  }
  toString() {
    return this.href;
  }
  toJSON() {
    return this.href;
  }
  static canParse(input, base) {
    try {
      new URL(input, base);
      return true;
    } catch {
      return false;
    }
  }
}

globalThis.URL = URL;
globalThis.URLSearchParams = URLSearchParams;

class TextEncoder {
  get encoding() {
    return "utf-8";
  }
  encode(input = "") {
    const text = String(input);
    const out = [];
    for (let i = 0; i < text.length; i++) {
      let c = text.charCodeAt(i);
      if (c >= 0xd800 && c <= 0xdbff && i + 1 < text.length) {
        const d = text.charCodeAt(i + 1);
        if (d >= 0xdc00 && d <= 0xdfff) {
          c = 0x10000 + ((c - 0xd800) << 10) + (d - 0xdc00);
          i++;
        }
      }
      if (c < 0x80) out.push(c);
      else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 0x3f));
      else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
      else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 0x3f), 0x80 | ((c >> 6) & 0x3f), 0x80 | (c & 0x3f));
    }
    return Uint8Array.from(out);
  }
  encodeInto(input, dest) {
    const bytes = this.encode(input);
    const n = Math.min(bytes.length, dest.length);
    dest.set(bytes.subarray(0, n));
    return { read: String(input).length, written: n };
  }
}

class TextDecoder {
  constructor(label = "utf-8") {
    this.encoding = String(label).toLowerCase();
  }
  decode(input) {
    if (input === undefined) return "";
    const bytes = input instanceof Uint8Array ? input : new Uint8Array(input.buffer ?? input);
    let out = "";
    for (let i = 0; i < bytes.length; ) {
      const b = bytes[i];
      let c;
      let n;
      if (b < 0x80) {
        c = b;
        n = 1;
      } else if (b >= 0xf0) {
        c = ((b & 0x07) << 18) | ((bytes[i + 1] & 0x3f) << 12) | ((bytes[i + 2] & 0x3f) << 6) | (bytes[i + 3] & 0x3f);
        n = 4;
      } else if (b >= 0xe0) {
        c = ((b & 0x0f) << 12) | ((bytes[i + 1] & 0x3f) << 6) | (bytes[i + 2] & 0x3f);
        n = 3;
      } else {
        c = ((b & 0x1f) << 6) | (bytes[i + 1] & 0x3f);
        n = 2;
      }
      out += String.fromCodePoint(c);
      i += n;
    }
    return out;
  }
}

if (typeof globalThis.crypto === "undefined") {
  const getRandomValues = (array) => {
    for (let i = 0; i < array.length; i++) array[i] = Math.floor(Math.random() * 256);
    return array;
  };
  globalThis.crypto = {
    getRandomValues,
    randomUUID() {
      const b = getRandomValues(new Uint8Array(16));
      b[6] = (b[6] & 0x0f) | 0x40;
      b[8] = (b[8] & 0x3f) | 0x80;
      const hex = Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
      return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
    },
  };
}
if (typeof globalThis.structuredClone !== "function") {
  globalThis.structuredClone = (value) => {
    const seen = new Map();
    const clone = (v) => {
      if (typeof v === "function" || typeof v === "symbol") {
        const message = `${String(v)} could not be cloned.`;
        throw typeof DOMException === "function" ? new DOMException(message, "DataCloneError") : Object.assign(new Error(message), { name: "DataCloneError" });
      }
      if (v === null || typeof v !== "object") return v;
      if (seen.has(v)) return seen.get(v);
      if (v instanceof Date) return new Date(v.getTime());
      if (v instanceof Map) {
        const out = new Map();
        seen.set(v, out);
        for (const [k, item] of v) out.set(clone(k), clone(item));
        return out;
      }
      if (v instanceof Set) {
        const out = new Set();
        seen.set(v, out);
        for (const item of v) out.add(clone(item));
        return out;
      }
      if (ArrayBuffer.isView(v)) return new v.constructor(v);
      const out = Array.isArray(v) ? [] : {};
      seen.set(v, out);
      for (const key of Object.keys(v)) out[key] = clone(v[key]);
      return out;
    };
    return clone(value);
  };
}
globalThis.TextEncoder = TextEncoder;
globalThis.TextDecoder = TextDecoder;
