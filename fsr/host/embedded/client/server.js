import { patchIsland } from "./boot.js";
import { refresh } from "./navigator.js";
import { PLACED_OPEN } from "./render.js";
import { get, key, set, subscribe, transaction } from "./store.js";
import { parsed, previousMarker } from "./rendered.js";
import { decodeValue, encodeValue } from "./values.js";
const STATE_PROP = "$s";
const READS_PROP = "$sk";
const STORE_PROP = "$store";
const RENDERED_STORE_PROP = "$sv";
function carriedProps(encoded) {
    const { [STATE_PROP]: state, [READS_PROP]: reads, [RENDERED_STORE_PROP]: rendered, ...own } = encoded ?? {};
    return {
        own,
        state,
        reads,
        rendered
    };
}
function storeMoved(island, rendered) {
    const from = rendered ?? {};
    for (const read of island.reads){
        const value = get(key(read));
        const was = from[read];
        if (value === undefined && was === undefined) continue;
        if (value === undefined || was === undefined) return true;
        if (JSON.stringify(encodeValue(value)) !== JSON.stringify(was)) return true;
    }
    return false;
}
const islands = new WeakMap();
export function isServerIsland(el) {
    return islands.has(el);
}
export function mountServer(el, module, encoded) {
    const { own, state, reads, rendered } = carriedProps(encoded);
    const island = {
        module,
        props: own,
        state: state ?? {},
        pending: false,
        listening: new Set(),
        reads: Array.isArray(reads) ? reads.map(String) : [],
        stale: false,
        applying: false,
        held: false,
        html: previousMarker(el),
        unsubscribe: []
    };
    islands.set(el, island);
    for (const read of island.reads){
        island.unsubscribe.push(subscribe(read, ()=>{
            if (island.applying) return;
            if (island.pending || island.held) island.stale = true;
            else void step(el, island, null, null);
        }));
    }
    if (!el.firstElementChild || storeMoved(island, rendered)) {
        void step(el, island, null, null);
        return;
    }
    listen(el, island);
}
export function pauseServer(el) {
    const island = islands.get(el);
    if (!island) return false;
    island.held = true;
    return true;
}
export function resumeServer(el) {
    const island = islands.get(el);
    if (!island) return;
    island.held = false;
    if (!island.stale || island.pending) return;
    island.stale = false;
    void step(el, island, null, null);
}
export async function patchServer(el, props, encoded) {
    const island = islands.get(el);
    if (!island) return false;
    const { own } = carriedProps(encoded ?? encodeValue(props));
    if (JSON.stringify(own) === JSON.stringify(island.props) && !island.stale) return true;
    island.props = own;
    await step(el, island, null, null);
    return true;
}
export function endServer(el) {
    const island = islands.get(el);
    if (!island) return;
    for (const stop of island.unsubscribe)stop();
    islands.delete(el);
}
function storeFor(island) {
    const out = {};
    for (const read of island.reads){
        const value = get(key(read));
        if (value !== undefined) out[read] = encodeValue(value);
    }
    return out;
}
function eventsBound(el) {
    const types = new Set();
    for (const bound of Array.from(el.querySelectorAll("[data-sf-on]"))){
        for (const pair of (bound.getAttribute("data-sf-on") ?? "").split(" ")){
            const type = pair.split(":")[0];
            if (type) types.add(type);
        }
    }
    return types;
}
function listen(el, island) {
    for (const type of eventsBound(el)){
        if (island.listening.has(type)) continue;
        island.listening.add(type);
        el.addEventListener(type, (event)=>{
            if (event.bubbles) void fire(el, island, type, event);
        });
        el.addEventListener(type, (event)=>{
            if (!event.bubbles) void fire(el, island, type, event);
        }, {
            capture: true
        });
    }
}
function handlerFor(el, target, type, bubbles) {
    if (!(target instanceof Element)) return null;
    const bound = target.closest("[data-sf-on]");
    if (!bound || !el.contains(bound)) return null;
    if (!bubbles && bound !== target) return null;
    for (const pair of (bound.getAttribute("data-sf-on") ?? "").split(" ")){
        const [event, handler] = pair.split(":");
        if (event === type && handler !== undefined) return handler;
    }
    return null;
}
async function fire(el, island, type, event) {
    const handler = handlerFor(el, event.target, type, event.bubbles);
    if (handler === null) return;
    if (type === "submit") event.preventDefault();
    if (island.pending) return;
    const target = event.target;
    const detail = {
        target: {
            value: target?.value ?? null,
            checked: target?.checked ?? null,
            name: target?.name ?? null
        },
        key: event.key ?? null
    };
    await step(el, island, handler, detail);
}
async function step(el, island, handler, event) {
    island.pending = true;
    el.setAttribute("data-sf-pending", "");
    try {
        const headers = {
            "content-type": "application/json"
        };
        if (typeof window !== "undefined") headers["x-sf-from"] = `${window.location.pathname}${window.location.search}`;
        const named = handler !== null && !/^\d+$/.test(handler);
        const props = island.reads.length === 0 ? island.props : {
            ...island.props,
            [STORE_PROP]: storeFor(island)
        };
        const body = JSON.stringify({
            props,
            state: island.state,
            handler: handler === null || named ? handler : Number(handler),
            event: encodeValue(event)
        });
        const res = await fetch(`/_sf/island/${encodeURIComponent(island.module)}`, {
            method: "POST",
            headers,
            body
        });
        const text = await res.text();
        if (!res.ok) {
            console.warn(`sf: island ${island.module} step failed with ${res.status}: ${text}`);
            return;
        }
        const answer = JSON.parse(text);
        island.state = answer.state;
        morph(el, answer.html, island.html ?? undefined);
        island.html = answer.html;
        listen(el, island);
        const written = Object.entries(answer.store ?? {});
        if (written.length > 0) {
            island.applying = true;
            try {
                transaction(()=>{
                    for (const [k, v] of written)set(key(k), decodeValue(v));
                });
            } finally{
                island.applying = false;
            }
        }
        if (answer.revalidate) await refresh();
    } finally{
        island.pending = false;
        el.removeAttribute("data-sf-pending");
    }
    if (island.stale && !island.held && islands.get(el) === island) {
        island.stale = false;
        await step(el, island, null, null);
    }
}
export function morph(el, html, before) {
    morphNodes(el, Array.from(el.childNodes), parsed(html), null, {
        nested: morphNested
    }, before === undefined ? null : parsed(before));
}
function keyOf(node) {
    if (!(node instanceof Element)) return null;
    const key = node.getAttribute("data-sf-key");
    if (key !== null) return key;
    const region = node.hasAttribute("data-sf-island") ? node.getAttribute("data-sf-region") : null;
    return region === null ? null : `region:${region}`;
}
function alike(a, b) {
    if (a.nodeType !== b.nodeType) return false;
    if (a instanceof Element && b instanceof Element && a.tagName !== b.tagName) return false;
    return keyOf(a) === keyOf(b);
}
function written(parent, old, before) {
    const out = new Map();
    if (before === null) {
        for (const n of old)out.set(n, n);
        return out;
    }
    let at = 0;
    for (const was of before){
        for(let k = at; k < old.length; k++){
            if (old[k].parentNode === parent && alike(old[k], was)) {
                out.set(old[k], was);
                at = k + 1;
                break;
            }
        }
    }
    return out;
}
export function morphNodes(parent, old, fresh, end, hooks, before = null) {
    const was = written(parent, old, before);
    let i = 0;
    for (const next of fresh){
        while(i < old.length && (old[i].parentNode !== parent || !was.has(old[i]))){
            if (old[i].parentNode !== parent) old.splice(i, 1);
            else i += 1;
        }
        const current = old[i];
        if (current && alike(was.get(current), next)) {
            morphNode(current, next, hooks, was.get(current));
            i += 1;
            continue;
        }
        const key = keyOf(next);
        const moved = key === null ? null : old.slice(i).find((candidate)=>candidate.parentNode === parent && was.has(candidate) && keyOf(was.get(candidate)) === key) ?? hooks.adopt?.(key) ?? null;
        if (moved) {
            parent.insertBefore(moved, current ?? end);
            const at = old.indexOf(moved);
            if (at !== -1) old.splice(at, 1);
            old.splice(i, 0, moved);
            morphNode(moved, next, hooks, was.get(moved) ?? moved);
        } else {
            const imported = document.importNode(next, true);
            parent.insertBefore(imported, current ?? end);
            old.splice(i, 0, imported);
            hooks.imported?.(imported);
        }
        i += 1;
    }
    for (const stale of old.slice(i)){
        if (stale.parentNode !== parent || !was.has(stale)) continue;
        hooks.drop?.(stale);
        parent.removeChild(stale);
    }
}
export function morphElement(current, next, hooks, was = current) {
    if (hooks.values !== "kept" || current.tagName !== "TEXTAREA") {
        morphNodes(current, Array.from(current.childNodes), Array.from(next.childNodes), null, hooks, was === current ? null : Array.from(was.childNodes));
    }
    morphAttributes(current, was, next, hooks.values === "kept");
}
function morphNode(current, next, hooks, was) {
    if (current.nodeType === Node.TEXT_NODE || current.nodeType === Node.COMMENT_NODE) {
        if (was.nodeValue !== next.nodeValue && current.nodeValue !== next.nodeValue) current.nodeValue = next.nodeValue;
        return;
    }
    if (!(current instanceof Element) || !(next instanceof Element) || !(was instanceof Element)) return;
    if (isPropsScript(current)) return;
    if (current.tagName === "SF-I") {
        hooks.nested(current, next);
        return;
    }
    if (hooks.opaque?.(current)) return;
    if (holdsPlaced(current)) {
        morphAttributes(current, was, next, hooks.values === "kept");
        return;
    }
    morphElement(current, next, hooks, was);
}
function holdsPlaced(el) {
    return Array.from(el.children).some((child)=>child.tagName === "TEMPLATE" && child.hasAttribute(PLACED_OPEN));
}
function isPropsScript(el) {
    return el.tagName === "SCRIPT" && el.hasAttribute("data-sf-props");
}
function morphNested(current, next) {
    const held = current.nextSibling;
    const wanted = next.nextSibling;
    if (!(held instanceof Element) || !(wanted instanceof Element) || !isPropsScript(held) || !isPropsScript(wanted)) return;
    const text = wanted.textContent ?? "";
    if (held.textContent === text) return;
    held.textContent = text;
    const raw = JSON.parse(text);
    const island = islands.get(current);
    if (island) {
        const { own, state } = carriedProps(raw);
        island.props = own;
        if (state !== undefined) island.state = state;
        void step(current, island, null, null);
        return;
    }
    void patchIsland(current, decodeValue(raw));
}
function morphAttributes(current, was, next, keepValues = false) {
    for (const attr of Array.from(was.attributes)){
        if (!next.hasAttribute(attr.name)) current.removeAttribute(attr.name);
    }
    for (const attr of Array.from(next.attributes)){
        if (was.getAttribute(attr.name) !== attr.value && current.getAttribute(attr.name) !== attr.value) current.setAttribute(attr.name, attr.value);
    }
    const focused = typeof document !== "undefined" && document.activeElement === current;
    if (!focused && !keepValues && "value" in current && "value" in next && "value" in was) {
        const control = current;
        const from = was;
        const wanted = next;
        if (from.value !== wanted.value && control.value !== wanted.value) control.value = wanted.value;
        if ("checked" in wanted && from.checked !== wanted.checked && control.checked !== wanted.checked) control.checked = wanted.checked;
    }
}
//# sourceMappingURL=server.js.map
