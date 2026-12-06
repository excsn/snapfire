import { onIslandMount } from "./boot.js";
import { onNavigation } from "./navigator.js";
const MOBILE = /Mobi|Android|iPhone/;
const TABLET = /iPad|Tablet/;
const INTERACTION_FLOOR_MS = 40;
const INTERACTIONS_KEPT = 10;
const INTERACTION_ID_STEP = 7;
const OTHER_ROUTE = "other";
const MAX_ERRORS = 20;
const MAX_EVENTS = 200;
const MAX_MESSAGE = 500;
const MAX_STACK_LINES = 20;
const SHIFT_GAP_MS = 1_000;
const SHIFT_WINDOW_MS = 5_000;
function deviceClass(agent) {
    if (TABLET.test(agent)) return "tablet";
    return MOBILE.test(agent) ? "mobile" : "desktop";
}
function traceOfPage() {
    return document.querySelector('meta[name="sf-trace"]')?.getAttribute("content") ?? undefined;
}
function routeOfPage() {
    return document.querySelector('meta[name="sf-route"]')?.getAttribute("content") ?? OTHER_ROUTE;
}
function observe(type, read, options = {}) {
    if (!PerformanceObserver.supportedEntryTypes?.includes(type)) return;
    new PerformanceObserver((list)=>list.getEntries().forEach(read)).observe({
        type,
        buffered: true,
        ...options
    });
}
function sessionId() {
    const bytes = new Uint8Array(16);
    crypto.getRandomValues(bytes);
    return Array.from(bytes, (byte)=>byte.toString(16).padStart(2, "0")).join("");
}
function layoutShifts() {
    let largest = 0;
    let burst = 0;
    let first = 0;
    let last = 0;
    observe("layout-shift", (entry)=>{
        const shift = entry;
        if (shift.hadRecentInput) return;
        if (burst > 0 && shift.startTime - last < SHIFT_GAP_MS && shift.startTime - first < SHIFT_WINDOW_MS) {
            burst += shift.value;
        } else {
            burst = shift.value;
            first = shift.startTime;
        }
        last = shift.startTime;
        largest = Math.max(largest, burst);
    });
    return ()=>largest;
}
function reported(error) {
    const known = error instanceof Error ? error : null;
    return {
        kind: known?.name ?? typeof error,
        message: (known ? known.message : String(error)).slice(0, MAX_MESSAGE),
        stack: (known?.stack ?? "").split("\n").slice(0, MAX_STACK_LINES).join("\n")
    };
}
export function interactionToNextPaint(longest, interactions) {
    if (longest.length === 0) return undefined;
    return longest[Math.min(longest.length - 1, Math.floor(interactions / 50))];
}
export function enableTelemetry(options) {
    if (Math.random() >= (options.sample ?? 1)) return;
    const landing = routeOfPage();
    let route = landing;
    const vitals = new Map();
    const [navigation] = performance.getEntriesByType("navigation");
    if (navigation) vitals.set("ttfb_ms", navigation.responseStart);
    observe("paint", (entry)=>{
        if (entry.name === "first-contentful-paint") vitals.set("fcp_ms", entry.startTime);
    });
    observe("largest-contentful-paint", (entry)=>vitals.set("lcp_ms", entry.startTime));
    const interactions = new Map();
    let lowestId = Infinity;
    let highestId = 0;
    const interacted = (entry)=>{
        const id = entry.interactionId;
        if (!id) return;
        lowestId = Math.min(lowestId, id);
        highestId = Math.max(highestId, id);
        interactions.set(id, Math.max(interactions.get(id) ?? 0, entry.duration));
    };
    observe("event", interacted, {
        durationThreshold: INTERACTION_FLOOR_MS
    });
    observe("first-input", interacted);
    const inp = ()=>{
        const counted = performance.interactionCount;
        const seen = interactions.size === 0 ? 0 : Math.round((highestId - lowestId) / INTERACTION_ID_STEP) + 1;
        const longest = [
            ...interactions.values()
        ].sort((a, b)=>b - a).slice(0, INTERACTIONS_KEPT);
        return interactionToNextPaint(longest, counted ?? seen);
    };
    const shifts = layoutShifts();
    const pending = new Map();
    const at = (name)=>{
        let held = pending.get(name);
        if (!held) {
            held = {
                samples: [],
                counts: new Map()
            };
            pending.set(name, held);
        }
        return held;
    };
    const count = (name, on)=>{
        const counts = at(on).counts;
        counts.set(name, (counts.get(name) ?? 0) + 1);
    };
    const id = sessionId();
    const events = [];
    const event = (kind, name, durationMs, traceId)=>{
        if (events.length >= MAX_EVENTS) return;
        const held = {
            atMs: Math.round(performance.now()),
            kind,
            name
        };
        if (durationMs !== undefined) held.durationMs = Math.round(durationMs);
        if (traceId) held.traceId = traceId;
        events.push(held);
    };
    let errors = [];
    const failed = (error)=>{
        count("js_errors", route);
        const report = reported(error);
        event("error", report.kind);
        if (errors.length < MAX_ERRORS) errors.push(report);
    };
    onIslandMount((_module, ms, broke)=>{
        at(route).samples.push([
            "island_mount_ms",
            ms
        ]);
        if (broke) count("island_failures", route);
    });
    onNavigation((to, ms, trace)=>{
        route = to ?? OTHER_ROUTE;
        at(route).samples.push([
            "route_transition_ms",
            ms
        ]);
        event("navigation", route, ms, trace ?? undefined);
    });
    window.addEventListener("error", (e)=>failed(e.error ?? e.message));
    window.addEventListener("unhandledrejection", (e)=>failed(e.reason));
    let vitalsSent = false;
    document.addEventListener("visibilitychange", ()=>{
        if (document.visibilityState !== "hidden") return;
        if (!vitalsSent) {
            vitalsSent = true;
            vitals.set("cls", shifts());
            const measured = inp();
            if (measured !== undefined) vitals.set("inp_ms", measured);
            at(landing).samples.unshift(...vitals);
        }
        at(route);
        const slow = options.slowMs !== undefined && (vitals.get("lcp_ms") ?? 0) >= options.slowMs;
        for (const [name, held] of pending){
            const report = {
                app: options.app,
                version: options.version,
                route: name,
                device: deviceClass(navigator.userAgent),
                samples: held.samples,
                counts: [
                    ...held.counts
                ],
                errors: name === route ? errors : []
            };
            if (name === landing && slow) report.traceId = traceOfPage();
            if (name === route) report.session = {
                id,
                durationMs: Math.round(performance.now()),
                events
            };
            void fetch(options.beacon, {
                method: "POST",
                keepalive: true,
                headers: {
                    "content-type": "application/json"
                },
                body: JSON.stringify(report)
            }).catch(()=>{});
        }
        pending.clear();
        errors = [];
    });
}
//# sourceMappingURL=telemetry.js.map
