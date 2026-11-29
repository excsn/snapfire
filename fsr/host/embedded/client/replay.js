const PREFIX = "$i";
const held = new Map();
export function holdCalls(hoisted) {
    if (hoisted === null || typeof hoisted !== "object") return;
    const table = hoisted;
    for (const key of Object.keys(table)){
        if (key.startsWith(PREFIX)) held.set(key, table[key]);
    }
}
export function callKey(call) {
    return PREFIX + written(call);
}
function written(v) {
    if (v === null || v === undefined) return "null";
    if (typeof v === "boolean") return v ? "true" : "false";
    if (typeof v === "number" || typeof v === "bigint") return String(v);
    if (typeof v === "string") return JSON.stringify(v);
    if (v instanceof Date) return String(v.getTime());
    if (Array.isArray(v)) return "[" + v.map(written).join(",") + "]";
    if (typeof v === "object" && Object.getPrototypeOf(v) === Object.prototype) {
        const o = v;
        const keys = Object.keys(o).filter((k)=>o[k] !== undefined).sort();
        return "{" + keys.map((k)=>JSON.stringify(k) + ":" + written(o[k])).join(",") + "}";
    }
    return "null";
}
function copied(v) {
    if (Array.isArray(v)) return v.map(copied);
    if (v !== null && typeof v === "object") {
        const out = {};
        for (const key of Object.keys(v))out[key] = copied(v[key]);
        return out;
    }
    return v;
}
export function answered(call, compute) {
    if (held.size === 0) return compute();
    const key = callKey(call);
    return held.has(key) ? copied(held.get(key)) : compute();
}
const FORMATTERS = {
    NumberFormat: {
        methods: [
            "formatToParts",
            "formatRange",
            "formatRangeToParts"
        ],
        bound: [
            "format"
        ],
        callable: true
    },
    DateTimeFormat: {
        methods: [
            "formatToParts",
            "formatRange",
            "formatRangeToParts"
        ],
        bound: [
            "format"
        ],
        callable: true
    },
    Collator: {
        methods: [],
        bound: [
            "compare"
        ],
        callable: true
    },
    PluralRules: {
        methods: [
            "select",
            "selectRange"
        ],
        bound: [],
        callable: false
    },
    ListFormat: {
        methods: [
            "format",
            "formatToParts"
        ],
        bound: [],
        callable: false
    },
    RelativeTimeFormat: {
        methods: [
            "format",
            "formatToParts"
        ],
        bound: [],
        callable: false
    },
    DisplayNames: {
        methods: [
            "of"
        ],
        bound: [],
        callable: false
    },
    DurationFormat: {
        methods: [
            "format",
            "formatToParts"
        ],
        bound: [],
        callable: false
    }
};
const made = new WeakMap();
const boundFns = new WeakMap();
function replayed(name, real) {
    const { methods, bound, callable } = FORMATTERS[name];
    class Replayed extends real {
        constructor(...args){
            super(...args);
            made.set(this, [
                args[0],
                args[1]
            ]);
        }
    }
    const proto = Replayed.prototype;
    const own = real.prototype;
    for (const method of methods){
        if (typeof own[method] !== "function") continue;
        proto[method] = function(...args) {
            const [locales, options] = made.get(this) ?? [
                undefined,
                undefined
            ];
            return answered([
                `${name}#${method}`,
                locales,
                options,
                ...args
            ], ()=>own[method].apply(this, args));
        };
    }
    for (const method of bound){
        const getter = Object.getOwnPropertyDescriptor(real.prototype, method)?.get;
        if (!getter) continue;
        Object.defineProperty(proto, method, {
            configurable: true,
            get () {
                let fns = boundFns.get(this);
                if (!fns) boundFns.set(this, fns = new Map());
                let fn = fns.get(method);
                if (!fn) {
                    const realFn = getter.call(this);
                    const [locales, options] = made.get(this) ?? [
                        undefined,
                        undefined
                    ];
                    fn = (...args)=>answered([
                            `${name}#${method}`,
                            locales,
                            options,
                            ...args
                        ], ()=>realFn(...args));
                    fns.set(method, fn);
                }
                return fn;
            }
        });
    }
    if (!callable) return Replayed;
    return new Proxy(Replayed, {
        apply: (target, _this, args)=>new target(...args)
    });
}
const wrapped = new Map();
function formatter(name) {
    if (!wrapped.has(name)) {
        const real = globalThis.Intl?.[name];
        wrapped.set(name, real === undefined ? undefined : replayed(name, real));
    }
    return wrapped.get(name);
}
export const Intl = new Proxy({}, {
    get: (_, key)=>typeof key === "string" && key in FORMATTERS ? formatter(key) : Reflect.get(globalThis.Intl, key),
    has: (_, key)=>Reflect.has(globalThis.Intl, key)
});
export function toLocaleString(target, ...args) {
    if (typeof target === "number" || typeof target === "bigint") return answered([
        "Number#toLocaleString",
        args[0],
        args[1],
        target
    ], ()=>target.toLocaleString(...args));
    if (target instanceof Date) return answered([
        "Date#toLocaleString",
        args[0],
        args[1],
        target
    ], ()=>target.toLocaleString(...args));
    if (Array.isArray(target)) return target.map((item)=>item === null || item === undefined ? "" : toLocaleString(item, ...args)).join(",");
    return target.toLocaleString(...args);
}
export function toLocaleDateString(target, ...args) {
    if (target instanceof Date) return answered([
        "Date#toLocaleDateString",
        args[0],
        args[1],
        target
    ], ()=>target.toLocaleDateString(...args));
    return target.toLocaleDateString(...args);
}
export function toLocaleTimeString(target, ...args) {
    if (target instanceof Date) return answered([
        "Date#toLocaleTimeString",
        args[0],
        args[1],
        target
    ], ()=>target.toLocaleTimeString(...args));
    return target.toLocaleTimeString(...args);
}
export function localeCompare(target, other, ...args) {
    const compare = target.localeCompare;
    if (typeof target === "string") return answered([
        "String#localeCompare",
        args[0],
        args[1],
        target,
        other
    ], ()=>compare.call(target, other, ...args));
    return compare.call(target, other, ...args);
}
//# sourceMappingURL=replay.js.map
