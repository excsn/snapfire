export type RefValue = { readonly kind: "action" | "module"; readonly id: string };
export type VariantValue = { readonly tag: string; readonly payload?: SfValue };
export type DoubleValue = { readonly value: number };

const REF_MARK = Symbol.for("sf.ref");
const VARIANT_MARK = Symbol.for("sf.variant");
const DOUBLE_MARK = Symbol.for("sf.double");

export function ref(kind: "action" | "module", id: string): RefValue {
  const v = { kind, id } as RefValue;
  (v as never as { [k: symbol]: boolean })[REF_MARK] = true;
  return Object.freeze(v);
}

export const actionRef = (id: string): RefValue => ref("action", id);
export const moduleRef = (id: string): RefValue => ref("module", id);

export function variant(tag: string, payload?: SfValue): VariantValue {
  const v = (payload === undefined ? { tag } : { tag, payload }) as VariantValue;
  (v as never as { [k: symbol]: boolean })[VARIANT_MARK] = true;
  return Object.freeze(v);
}

/** A number the server must read as a double, whatever its magnitude. JS has one number type, so `0` and `2` encode as integers and a contract saying `f64` refuses them; `f64(0)` says which one was meant. Decoding never returns this: a double comes back as a plain number. */
export function f64(value: number): DoubleValue {
  const v = { value } as DoubleValue;
  (v as never as { [k: symbol]: boolean })[DOUBLE_MARK] = true;
  return Object.freeze(v);
}

export function isRef(v: unknown): v is RefValue {
  return typeof v === "object" && v !== null && (v as { [k: symbol]: unknown })[REF_MARK] === true;
}

export function isVariant(v: unknown): v is VariantValue {
  return typeof v === "object" && v !== null && (v as { [k: symbol]: unknown })[VARIANT_MARK] === true;
}

/** Whether a union value carries `tag`, narrowing it to that arm: `is(category, "done")`. `tag` must be one of the union's tags. The server render reads it as `value.tag === tag`. */
export function is<U extends { readonly tag: string }, T extends U["tag"]>(value: U, tag: T): value is Extract<U, { readonly tag: T }> {
  return value.tag === tag;
}

export function isDouble(v: unknown): v is DoubleValue {
  return typeof v === "object" && v !== null && (v as { [k: symbol]: unknown })[DOUBLE_MARK] === true;
}

export type SfValue =
  | null
  | undefined
  | boolean
  | number
  | bigint
  | string
  | Uint8Array
  | Uint8ClampedArray
  | Int8Array
  | Int16Array
  | Uint16Array
  | Int32Array
  | Uint32Array
  | BigInt64Array
  | BigUint64Array
  | Float32Array
  | Float64Array
  | SfValue[]
  | Date
  | URL
  | ArrayBuffer
  | DataView
  | RegExp
  | Map<SfValue, SfValue>
  | Set<SfValue>
  | RefValue
  | VariantValue
  | DoubleValue
  | { [key: string]: SfValue };

/** The variant tags a `Date`, a `Map`, a `Set`, a `URL`, a `bigint`, an `ArrayBuffer`, a `DataView` and a `RegExp` travel under. The server reads the payload as the plain value it lowers the type to; the browser makes the real type. */
const DATE_TAG = "$date";
const MAP_TAG = "$map";
const SET_TAG = "$set";
const BIGINT_TAG = "$bigint";
const URL_TAG = "$url";
/** An `ArrayBuffer` and a `DataView` travel as their bytes. */
const ARRAY_BUFFER_TAG = "$arraybuffer";
const DATA_VIEW_TAG = "$dataview";
/** A `RegExp` travels as its source and its flags. */
const REGEXP_TAG = "$regexp";
/** A Temporal value travels as its type's name and its canonical string, `["PlainDate", "2024-02-29"]`. */
const TEMPORAL_TAG = "$temporal";
const TEMPORAL_TYPES = ["Instant", "PlainDate", "PlainTime", "PlainDateTime", "ZonedDateTime", "Duration"] as const;

/** The global `Temporal`, absent in a browser that has not shipped it. */
function temporalGlobal(): Record<string, { from(text: string): SfValue }> | undefined {
  return (globalThis as { Temporal?: Record<string, { from(text: string): SfValue }> }).Temporal;
}

/** `[type, text]` of a value that is one of the Temporal types this client carries. */
function temporalOf(v: unknown): [string, string] | undefined {
  const temporal = temporalGlobal();
  if (!temporal || typeof v !== "object" || v === null) return undefined;
  for (const name of TEMPORAL_TYPES) {
    const type = temporal[name] as unknown as (new (...args: never[]) => object) | undefined;
    if (type && v instanceof type) return [name, String(v)];
  }
  return undefined;
}

/** Each typed array's short name on the wire and the global that constructs it. A `Uint8Array` is not among them: it travels as bytes. */
const TYPED_ARRAYS: [string, string][] = [
  ["i8", "Int8Array"],
  ["u8c", "Uint8ClampedArray"],
  ["i16", "Int16Array"],
  ["u16", "Uint16Array"],
  ["i32", "Int32Array"],
  ["u32", "Uint32Array"],
  ["f16", "Float16Array"],
  ["f32", "Float32Array"],
  ["f64", "Float64Array"],
  ["i64", "BigInt64Array"],
  ["u64", "BigUint64Array"],
];

type TypedArrayConstructor = new (buffer: ArrayBuffer) => SfValue;

/** The global `name` names, absent in a browser that has not shipped it, as `Float16Array` is in an older one. */
function typedArrayConstructor(name: string): TypedArrayConstructor | undefined {
  return (globalThis as unknown as Record<string, TypedArrayConstructor | undefined>)[name];
}

function bytesFromBase64(b64: string): Uint8Array<ArrayBuffer> {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    bytes[i] = bin.charCodeAt(i);
  }
  return bytes;
}

function decodeFloat(v: unknown): number {
  if (v === "nan") return NaN;
  if (v === "inf") return Infinity;
  if (v === "-inf") return -Infinity;
  return v as number;
}

function decodeTagged(obj: { [key: string]: unknown }): SfValue {
  const tag = obj["$"] as string;
  switch (tag) {
    case "i":
    case "u": {
      const big = BigInt(obj["v"] as string);
      return big >= BigInt(Number.MIN_SAFE_INTEGER) && big <= BigInt(Number.MAX_SAFE_INTEGER)
        ? Number(big)
        : big;
    }
    case "f":
    case "f32":
      return decodeFloat(obj["v"]);
    case "b":
      return bytesFromBase64(obj["v"] as string);
    case "ta": {
      const kind = obj["k"] as string;
      const bytes = bytesFromBase64(obj["v"] as string);
      if (kind === "u8") return bytes;
      const known = TYPED_ARRAYS.find(([tag]) => tag === kind);
      if (!known) throw new Error(`unknown typed array kind: ${kind}`);
      const ctor = typedArrayConstructor(known[1]);
      if (!ctor) throw new Error(`this browser has no ${known[1]}`);
      return new ctor(bytes.buffer);
    }
    case "m": {
      const out: { [key: string]: SfValue } = {};
      for (const [k, v] of obj["v"] as [string, unknown][]) {
        out[k] = decodeValue(v);
      }
      return out;
    }
    case "var": {
      const t = obj["t"] as string;
      const payload = obj["p"];
      switch (t) {
        case DATE_TAG:
          return new Date(decodeValue(payload) as number);
        case MAP_TAG:
          return new Map((payload as [unknown, unknown][]).map(([k, v]) => [decodeValue(k), decodeValue(v)]));
        case SET_TAG:
          return new Set((payload as unknown[]).map(decodeValue));
        case BIGINT_TAG:
          return BigInt(decodeValue(payload) as number | bigint | string);
        case URL_TAG:
          return new URL(decodeValue(payload) as string);
        case ARRAY_BUFFER_TAG:
          return (decodeValue(payload) as Uint8Array<ArrayBuffer>).buffer;
        case DATA_VIEW_TAG:
          return new DataView((decodeValue(payload) as Uint8Array<ArrayBuffer>).buffer);
        case REGEXP_TAG: {
          const [source, flags] = decodeValue(payload) as [string, string];
          return new RegExp(source, flags);
        }
        case TEMPORAL_TAG: {
          const [name, text] = decodeValue(payload) as [string, string];
          const temporal = temporalGlobal();
          return temporal && temporal[name] ? temporal[name].from(text) : text;
        }
      }
      return payload === undefined ? variant(t) : variant(t, decodeValue(payload));
    }
    case "ref":
      return ref(obj["k"] as "action" | "module", obj["id"] as string);
    case "undef":
      return undefined;
    default:
      throw new Error(`unknown value tag: ${tag}`);
  }
}

/** Decodes the JSON pair's output back into JS values. Untagged JSON passes through untouched. */
export function decodeValue(json: unknown): SfValue {
  if (json === null || typeof json === "boolean" || typeof json === "number" || typeof json === "string") {
    return json;
  }
  if (Array.isArray(json)) {
    return json.map(decodeValue);
  }
  const obj = json as { [key: string]: unknown };
  if (typeof obj["$"] === "string") {
    return decodeTagged(obj);
  }
  const out: { [key: string]: SfValue } = {};
  for (const key of Object.keys(obj)) {
    out[key] = decodeValue(obj[key]);
  }
  return out;
}

function base64FromBytes(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin);
}

const I128_MAX = (1n << 127n) - 1n;
const I128_MIN = -(1n << 127n);
const U128_MAX = (1n << 128n) - 1n;

/** Encodes JS values into the JSON pair's tagged form for the server. JS has one number type, so an integral number arrives as an Int; a `Uint8Array` arrives as bytes and any other typed array under its element. */
export function encodeValue(v: SfValue): unknown {
  if (v === undefined) return { $: "undef" };
  if (v === null || typeof v === "boolean" || typeof v === "string") return v;
  if (typeof v === "number") {
    if (Number.isNaN(v)) return { $: "f", v: "nan" };
    if (v === Infinity) return { $: "f", v: "inf" };
    if (v === -Infinity) return { $: "f", v: "-inf" };
    return v;
  }
  if (typeof v === "bigint") {
    if (v >= I128_MIN && v <= I128_MAX) return { $: "i", v: v.toString() };
    if (v > I128_MAX && v <= U128_MAX) return { $: "u", v: v.toString() };
    throw new Error("bigint outside the value model's integer range");
  }
  if (v instanceof Uint8Array) return { $: "b", v: base64FromBytes(v) };
  if (v instanceof ArrayBuffer) return { $: "var", t: ARRAY_BUFFER_TAG, p: { $: "b", v: base64FromBytes(new Uint8Array(v)) } };
  if (v instanceof DataView) return { $: "var", t: DATA_VIEW_TAG, p: { $: "b", v: base64FromBytes(new Uint8Array(v.buffer as ArrayBuffer, v.byteOffset, v.byteLength)) } };
  if (v instanceof RegExp) return { $: "var", t: REGEXP_TAG, p: [v.source, v.flags] };
  if (ArrayBuffer.isView(v)) {
    const view = v as ArrayBufferView;
    const known = TYPED_ARRAYS.find(([, name]) => {
      const ctor = typedArrayConstructor(name);
      return ctor !== undefined && view instanceof ctor;
    });
    if (known) return { $: "ta", k: known[0], v: base64FromBytes(new Uint8Array(view.buffer as ArrayBuffer, view.byteOffset, view.byteLength)) };
  }
  if (Array.isArray(v)) return v.map(encodeValue);
  if (v instanceof Date) return { $: "var", t: DATE_TAG, p: encodeValue(v.getTime()) };
  if (v instanceof Map) return { $: "var", t: MAP_TAG, p: Array.from(v, ([k, val]) => [encodeValue(k), encodeValue(val)]) };
  if (v instanceof Set) return { $: "var", t: SET_TAG, p: Array.from(v, encodeValue) };
  if (v instanceof URL) return { $: "var", t: URL_TAG, p: v.href };
  const temporal = temporalOf(v);
  if (temporal) return { $: "var", t: TEMPORAL_TAG, p: temporal };
  if (isDouble(v)) {
    const n = v.value;
    if (Number.isNaN(n)) return { $: "f", v: "nan" };
    if (n === Infinity) return { $: "f", v: "inf" };
    if (n === -Infinity) return { $: "f", v: "-inf" };
    return { $: "f", v: n };
  }
  if (isRef(v)) return { $: "ref", k: v.kind, id: v.id };
  if (isVariant(v)) {
    return v.payload === undefined ? { $: "var", t: v.tag } : { $: "var", t: v.tag, p: encodeValue(v.payload) };
  }
  const obj = v as { [key: string]: SfValue };
  if (Object.prototype.hasOwnProperty.call(obj, "$")) {
    return { $: "m", v: Object.keys(obj).filter((k) => obj[k] !== undefined).map((k) => [k, encodeValue(obj[k])]) };
  }
  const out: { [key: string]: unknown } = {};
  for (const key of Object.keys(obj)) {
    if (obj[key] !== undefined) out[key] = encodeValue(obj[key]);
  }
  return out;
}
