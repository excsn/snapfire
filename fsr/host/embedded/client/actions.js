import { clearRouterCache, navigate, refresh } from "./navigator.js";
import { decodeValue, encodeValue } from "./values.js";
export class ActionFailure extends Error {
    kind;
    constructor(kind, message){
        super(message);
        this.name = "ActionFailure";
        this.kind = kind;
    }
}
function failure(status, statusText, text) {
    try {
        const body = JSON.parse(text);
        if (body !== null && typeof body === "object" && typeof body.kind === "string") {
            return new ActionFailure(body.kind, typeof body.message === "string" ? body.message : statusText);
        }
    } catch  {}
    return new ActionFailure(kindOf(status), text.trim() || statusText || `HTTP ${status}`);
}
const KINDS = new Map([
    [
        400,
        "invalid"
    ],
    [
        401,
        "unauthorized"
    ],
    [
        402,
        "payment_required"
    ],
    [
        403,
        "forbidden"
    ],
    [
        404,
        "not_found"
    ],
    [
        405,
        "method_not_allowed"
    ],
    [
        406,
        "not_acceptable"
    ],
    [
        407,
        "proxy_authentication_required"
    ],
    [
        408,
        "request_timeout"
    ],
    [
        409,
        "conflict"
    ],
    [
        410,
        "gone"
    ],
    [
        411,
        "length_required"
    ],
    [
        412,
        "precondition_failed"
    ],
    [
        413,
        "content_too_large"
    ],
    [
        414,
        "uri_too_long"
    ],
    [
        415,
        "unsupported_media_type"
    ],
    [
        416,
        "range_not_satisfiable"
    ],
    [
        417,
        "expectation_failed"
    ],
    [
        421,
        "misdirected_request"
    ],
    [
        422,
        "unprocessable_content"
    ],
    [
        423,
        "locked"
    ],
    [
        424,
        "failed_dependency"
    ],
    [
        425,
        "too_early"
    ],
    [
        426,
        "upgrade_required"
    ],
    [
        428,
        "precondition_required"
    ],
    [
        429,
        "too_many_requests"
    ],
    [
        431,
        "request_header_fields_too_large"
    ],
    [
        451,
        "unavailable_for_legal_reasons"
    ],
    [
        500,
        "internal"
    ],
    [
        501,
        "not_implemented"
    ],
    [
        502,
        "bad_gateway"
    ],
    [
        503,
        "unavailable"
    ],
    [
        504,
        "timeout"
    ],
    [
        505,
        "http_version_not_supported"
    ],
    [
        506,
        "variant_also_negotiates"
    ],
    [
        507,
        "insufficient_storage"
    ],
    [
        508,
        "loop_detected"
    ],
    [
        510,
        "not_extended"
    ],
    [
        511,
        "network_authentication_required"
    ]
]);
function kindOf(status) {
    return KINDS.get(status) ?? (status >= 400 && status < 500 ? "invalid" : "internal");
}
export async function upload(id, form, opts) {
    const headers = {
        accept: "application/json"
    };
    if (typeof window !== "undefined") headers["x-sf-from"] = `${window.location.pathname}${window.location.search}`;
    const res = await fetch(`/_sf/action/${encodeURIComponent(id)}`, {
        method: "POST",
        headers,
        body: form
    });
    const text = await res.text();
    if (!res.ok) {
        throw failure(res.status, res.statusText, text);
    }
    const result = decodeValue(JSON.parse(text));
    await settle(res, opts);
    return result;
}
async function settle(res, opts) {
    const to = res.headers.get("x-sf-redirect");
    if (to !== null) {
        clearRouterCache();
        await navigate(to);
    } else if (opts?.revalidate !== false) {
        await refresh();
    }
}
export function action(id, opts) {
    return async (input = {})=>{
        const headers = {
            "content-type": "application/json"
        };
        if (typeof window !== "undefined") headers["x-sf-from"] = `${window.location.pathname}${window.location.search}`;
        const res = await fetch(`/_sf/action/${encodeURIComponent(id)}`, {
            method: "POST",
            headers,
            body: JSON.stringify(encodeValue(input))
        });
        const text = await res.text();
        if (!res.ok) {
            throw failure(res.status, res.statusText, text);
        }
        const result = decodeValue(JSON.parse(text));
        await settle(res, opts);
        return result;
    };
}
//# sourceMappingURL=actions.js.map
