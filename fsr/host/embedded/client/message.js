const made = new Map();
function formatter(key, make) {
    let held = made.get(key);
    if (held === undefined) {
        if (made.size >= 64) made.clear();
        held = make();
        made.set(key, held);
    }
    return held;
}
function numbers(locale, options) {
    return formatter(`n ${locale} ${JSON.stringify(options)}`, ()=>new Intl.NumberFormat(locale, options));
}
function dates(locale, options) {
    return formatter(`d ${locale} ${JSON.stringify(options)}`, ()=>new Intl.DateTimeFormat(locale, {
            ...options,
            timeZone: "UTC"
        }));
}
function categories(locale, ordinal) {
    return formatter(`p ${locale} ${ordinal}`, ()=>new Intl.PluralRules(locale, {
            type: ordinal ? "ordinal" : "cardinal"
        }));
}
function numeric(value) {
    if (typeof value === "number") return value;
    return typeof value === "bigint" ? Number(value) : null;
}
function instant(value) {
    const date = value instanceof Date ? value : typeof value === "number" || typeof value === "string" ? new Date(value) : null;
    return date !== null && !Number.isNaN(date.getTime()) ? date : null;
}
function chosen(cases, key) {
    if (Object.prototype.hasOwnProperty.call(cases, key)) return cases[key];
    return Object.prototype.hasOwnProperty.call(cases, "other") ? cases.other : "";
}
function write(out, text) {
    if (text === "") return;
    const last = out.length - 1;
    if (typeof out[last] === "string") out[last] = out[last] + text;
    else out.push(text);
}
function walk(message, args, locale, pound, out) {
    if (typeof message === "string") return write(out, message);
    for (const part of message){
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
        switch(part[0]){
            case "a":
                write(out, value === undefined || value === null || typeof value === "object" ? unfilled : String(value));
                break;
            case "n":
                {
                    const n = numeric(value);
                    write(out, n === null ? unfilled : numbers(locale, part[2]).format(n));
                    break;
                }
            case "d":
            case "c":
                {
                    const at = instant(value);
                    write(out, at === null ? unfilled : dates(locale, part[0] === "d" ? {
                        dateStyle: part[2]
                    } : {
                        timeStyle: part[2]
                    }).format(at));
                    break;
                }
            case "p":
            case "o":
                {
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
            case "t":
                {
                    const children = [];
                    walk(part[2], args, locale, pound, children);
                    out.push({
                        tag: name,
                        children
                    });
                    break;
                }
        }
    }
}
export function fill(message, args, locale) {
    const out = [];
    walk(message, args ?? {}, locale, "#", out);
    return out;
}
export function firstTag(pieces) {
    for (const piece of pieces)if (typeof piece !== "string") return piece.tag;
    return null;
}
//# sourceMappingURL=message.js.map
