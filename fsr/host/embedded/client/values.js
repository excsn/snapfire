const REF_MARK = Symbol.for("sf.ref");
const VARIANT_MARK = Symbol.for("sf.variant");
const DOUBLE_MARK = Symbol.for("sf.double");
export function ref(kind, id) {
    const v = {
        kind,
        id
    };
    v[REF_MARK] = true;
    return Object.freeze(v);
}
export const actionRef = (id)=>ref("action", id);
export const moduleRef = (id)=>ref("module", id);
export function variant(tag, payload) {
    const v = payload === undefined ? {
        tag
    } : {
        tag,
        payload
    };
    v[VARIANT_MARK] = true;
    return Object.freeze(v);
}
export function f64(value) {
    const v = {
        value
    };
    v[DOUBLE_MARK] = true;
    return Object.freeze(v);
}
export function isRef(v) {
    return typeof v === "object" && v !== null && v[REF_MARK] === true;
}
export function isVariant(v) {
    return typeof v === "object" && v !== null && v[VARIANT_MARK] === true;
}
export function is(value, tag) {
    return value.tag === tag;
}
export function isDouble(v) {
    return typeof v === "object" && v !== null && v[DOUBLE_MARK] === true;
}
const DATE_TAG = "$date";
const MAP_TAG = "$map";
const SET_TAG = "$set";
const BIGINT_TAG = "$bigint";
const URL_TAG = "$url";
const ARRAY_BUFFER_TAG = "$arraybuffer";
const DATA_VIEW_TAG = "$dataview";
const REGEXP_TAG = "$regexp";
const TEMPORAL_TAG = "$temporal";
const TEMPORAL_TYPES = [
    "Instant",
    "PlainDate",
    "PlainTime",
    "PlainDateTime",
    "ZonedDateTime",
    "Duration"
];
function temporalGlobal() {
    return globalThis.Temporal;
}
function temporalOf(v) {
    const temporal = temporalGlobal();
    if (!temporal || typeof v !== "object" || v === null) return undefined;
    for (const name of TEMPORAL_TYPES){
        const type = temporal[name];
        if (type && v instanceof type) return [
            name,
            String(v)
        ];
    }
    return undefined;
}
const TYPED_ARRAYS = [
    [
        "i8",
        "Int8Array"
    ],
    [
        "u8c",
        "Uint8ClampedArray"
    ],
    [
        "i16",
        "Int16Array"
    ],
    [
        "u16",
        "Uint16Array"
    ],
    [
        "i32",
        "Int32Array"
    ],
    [
        "u32",
        "Uint32Array"
    ],
    [
        "f16",
        "Float16Array"
    ],
    [
        "f32",
        "Float32Array"
    ],
    [
        "f64",
        "Float64Array"
    ],
    [
        "i64",
        "BigInt64Array"
    ],
    [
        "u64",
        "BigUint64Array"
    ]
];
function typedArrayConstructor(name) {
    return globalThis[name];
}
function bytesFromBase64(b64) {
    const bin = atob(b64);
    const bytes = new Uint8Array(bin.length);
    for(let i = 0; i < bin.length; i++){
        bytes[i] = bin.charCodeAt(i);
    }
    return bytes;
}
function decodeFloat(v) {
    if (v === "nan") return NaN;
    if (v === "inf") return Infinity;
    if (v === "-inf") return -Infinity;
    return v;
}
function decodeTagged(obj) {
    const tag = obj["$"];
    switch(tag){
        case "i":
        case "u":
            {
                const big = BigInt(obj["v"]);
                return big >= BigInt(Number.MIN_SAFE_INTEGER) && big <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(big) : big;
            }
        case "f":
        case "f32":
            return decodeFloat(obj["v"]);
        case "b":
            return bytesFromBase64(obj["v"]);
        case "ta":
            {
                const kind = obj["k"];
                const bytes = bytesFromBase64(obj["v"]);
                if (kind === "u8") return bytes;
                const known = TYPED_ARRAYS.find(([tag])=>tag === kind);
                if (!known) throw new Error(`unknown typed array kind: ${kind}`);
                const ctor = typedArrayConstructor(known[1]);
                if (!ctor) throw new Error(`this browser has no ${known[1]}`);
                return new ctor(bytes.buffer);
            }
        case "m":
            {
                const out = {};
                for (const [k, v] of obj["v"]){
                    out[k] = decodeValue(v);
                }
                return out;
            }
        case "var":
            {
                const t = obj["t"];
                const payload = obj["p"];
                switch(t){
                    case DATE_TAG:
                        return new Date(decodeValue(payload));
                    case MAP_TAG:
                        return new Map(payload.map(([k, v])=>[
                                decodeValue(k),
                                decodeValue(v)
                            ]));
                    case SET_TAG:
                        return new Set(payload.map(decodeValue));
                    case BIGINT_TAG:
                        return BigInt(decodeValue(payload));
                    case URL_TAG:
                        return new URL(decodeValue(payload));
                    case ARRAY_BUFFER_TAG:
                        return decodeValue(payload).buffer;
                    case DATA_VIEW_TAG:
                        return new DataView(decodeValue(payload).buffer);
                    case REGEXP_TAG:
                        {
                            const [source, flags] = decodeValue(payload);
                            return new RegExp(source, flags);
                        }
                    case TEMPORAL_TAG:
                        {
                            const [name, text] = decodeValue(payload);
                            const temporal = temporalGlobal();
                            return temporal && temporal[name] ? temporal[name].from(text) : text;
                        }
                }
                return payload === undefined ? variant(t) : variant(t, decodeValue(payload));
            }
        case "ref":
            return ref(obj["k"], obj["id"]);
        case "undef":
            return undefined;
        default:
            throw new Error(`unknown value tag: ${tag}`);
    }
}
export function decodeValue(json) {
    if (json === null || typeof json === "boolean" || typeof json === "number" || typeof json === "string") {
        return json;
    }
    if (Array.isArray(json)) {
        return json.map(decodeValue);
    }
    const obj = json;
    if (typeof obj["$"] === "string") {
        return decodeTagged(obj);
    }
    const out = {};
    for (const key of Object.keys(obj)){
        out[key] = decodeValue(obj[key]);
    }
    return out;
}
function base64FromBytes(bytes) {
    let bin = "";
    for(let i = 0; i < bytes.length; i++)bin += String.fromCharCode(bytes[i]);
    return btoa(bin);
}
const I128_MAX = (1n << 127n) - 1n;
const I128_MIN = -(1n << 127n);
const U128_MAX = (1n << 128n) - 1n;
export function encodeValue(v) {
    if (v === undefined) return {
        $: "undef"
    };
    if (v === null || typeof v === "boolean" || typeof v === "string") return v;
    if (typeof v === "number") {
        if (Number.isNaN(v)) return {
            $: "f",
            v: "nan"
        };
        if (v === Infinity) return {
            $: "f",
            v: "inf"
        };
        if (v === -Infinity) return {
            $: "f",
            v: "-inf"
        };
        return v;
    }
    if (typeof v === "bigint") {
        if (v >= I128_MIN && v <= I128_MAX) return {
            $: "i",
            v: v.toString()
        };
        if (v > I128_MAX && v <= U128_MAX) return {
            $: "u",
            v: v.toString()
        };
        throw new Error("bigint outside the value model's integer range");
    }
    if (v instanceof Uint8Array) return {
        $: "b",
        v: base64FromBytes(v)
    };
    if (v instanceof ArrayBuffer) return {
        $: "var",
        t: ARRAY_BUFFER_TAG,
        p: {
            $: "b",
            v: base64FromBytes(new Uint8Array(v))
        }
    };
    if (v instanceof DataView) return {
        $: "var",
        t: DATA_VIEW_TAG,
        p: {
            $: "b",
            v: base64FromBytes(new Uint8Array(v.buffer, v.byteOffset, v.byteLength))
        }
    };
    if (v instanceof RegExp) return {
        $: "var",
        t: REGEXP_TAG,
        p: [
            v.source,
            v.flags
        ]
    };
    if (ArrayBuffer.isView(v)) {
        const view = v;
        const known = TYPED_ARRAYS.find(([, name])=>{
            const ctor = typedArrayConstructor(name);
            return ctor !== undefined && view instanceof ctor;
        });
        if (known) return {
            $: "ta",
            k: known[0],
            v: base64FromBytes(new Uint8Array(view.buffer, view.byteOffset, view.byteLength))
        };
    }
    if (Array.isArray(v)) return v.map(encodeValue);
    if (v instanceof Date) return {
        $: "var",
        t: DATE_TAG,
        p: encodeValue(v.getTime())
    };
    if (v instanceof Map) return {
        $: "var",
        t: MAP_TAG,
        p: Array.from(v, ([k, val])=>[
                encodeValue(k),
                encodeValue(val)
            ])
    };
    if (v instanceof Set) return {
        $: "var",
        t: SET_TAG,
        p: Array.from(v, encodeValue)
    };
    if (v instanceof URL) return {
        $: "var",
        t: URL_TAG,
        p: v.href
    };
    const temporal = temporalOf(v);
    if (temporal) return {
        $: "var",
        t: TEMPORAL_TAG,
        p: temporal
    };
    if (isDouble(v)) {
        const n = v.value;
        if (Number.isNaN(n)) return {
            $: "f",
            v: "nan"
        };
        if (n === Infinity) return {
            $: "f",
            v: "inf"
        };
        if (n === -Infinity) return {
            $: "f",
            v: "-inf"
        };
        return {
            $: "f",
            v: n
        };
    }
    if (isRef(v)) return {
        $: "ref",
        k: v.kind,
        id: v.id
    };
    if (isVariant(v)) {
        return v.payload === undefined ? {
            $: "var",
            t: v.tag
        } : {
            $: "var",
            t: v.tag,
            p: encodeValue(v.payload)
        };
    }
    const obj = v;
    if (Object.prototype.hasOwnProperty.call(obj, "$")) {
        return {
            $: "m",
            v: Object.keys(obj).filter((k)=>obj[k] !== undefined).map((k)=>[
                    k,
                    encodeValue(obj[k])
                ])
        };
    }
    const out = {};
    for (const key of Object.keys(obj)){
        if (obj[key] !== undefined) out[key] = encodeValue(obj[key]);
    }
    return out;
}
//# sourceMappingURL=values.js.map
