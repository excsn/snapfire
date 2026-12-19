import { enableEmbeds } from "./embed.js";
import { adoptCatalog, adoptLocale } from "./locale.js";
import { loadDeclaredScripts, loadMarkedScript } from "./script.js";
import { settlePlaced, unplaced } from "./places.js";
import { enablePwa } from "./pwa.js";
import { CHILDREN_ATTR, MARKUP_ATTR, REGION_KEY, SSR_ATTR } from "./render.js";
import { holdCalls } from "./replay.js";
import { endServer, isServerIsland, mountServer, patchServer, pauseServer, resumeServer } from "./server.js";
import { adopt, isPending, whenSettled } from "./store.js";
import { decodeValue, isRef } from "./values.js";
const mounted = new WeakMap();
const paused = new WeakSet();
const pending = new WeakMap();
const islands = new Map();
export function registerIsland(moduleId, entry) {
    deferred.delete(moduleId);
    islands.set(moduleId, entry);
}
const deferred = new Map();
const adapting = new Set();
const adapted = new Map();
export function registerDeferredIsland(moduleId, island) {
    const adapter = adapted.get(island.adapter);
    if (adapter) {
        deferred.delete(moduleId);
        islands.set(moduleId, {
            loader: island.loader,
            when: island.when,
            ...adapter
        });
        return;
    }
    islands.delete(moduleId);
    deferred.set(moduleId, island);
}
function adapt(moduleId) {
    const island = deferred.get(moduleId);
    if (!island) return false;
    const load = island.adapter;
    if (adapting.has(load)) return true;
    adapting.add(load);
    loading += 1;
    load().then((adapter)=>{
        adapted.set(load, adapter);
        for (const [id, waiting] of Array.from(deferred)){
            if (waiting.adapter !== load) continue;
            deferred.delete(id);
            islands.set(id, {
                loader: waiting.loader,
                when: waiting.when,
                ...adapter
            });
        }
        scan(document);
    }).catch((err)=>console.warn(`sf: loading the adapter for ${moduleId} failed`, err)).finally(()=>{
        adapting.delete(load);
        loading -= 1;
        report();
    });
    return true;
}
const modules = new Map();
export function registerModule(file, loader) {
    modules.set(file, loader);
}
async function resolveModuleRefs(props) {
    const refs = [];
    const walk = (value, set)=>{
        if (isRef(value)) {
            if (value.kind === "module") refs.push({
                id: value.id,
                set
            });
            return;
        }
        if (Array.isArray(value)) {
            value.forEach((item, i)=>walk(item, (v)=>value[i] = v));
            return;
        }
        if (value && typeof value === "object" && Object.getPrototypeOf(value) === Object.prototype) {
            const record = value;
            for (const key of Object.keys(record))walk(record[key], (v)=>record[key] = v);
        }
    };
    for (const key of Object.keys(props))walk(props[key], (v)=>props[key] = v);
    if (refs.length === 0) return props;
    await Promise.all(refs.map(async ({ id, set })=>{
        const at = id.lastIndexOf("#");
        const file = at < 0 ? id : id.slice(0, at);
        const name = at < 0 ? "default" : id.slice(at + 1);
        const loader = modules.get(file);
        if (!loader) {
            console.warn(`sf: no module registered for ${file}`);
            return;
        }
        const mod = await loader();
        set(mod[name]);
    }));
    return props;
}
export function registeredIslands() {
    return islands;
}
export function deferredIslands() {
    return deferred;
}
const HOISTED = "$h";
function rawPropsFor(root, id) {
    const script = root.querySelector(`script[data-sf-props="${id}"]`) ?? document.querySelector(`script[data-sf-props="${id}"]`);
    if (!script || !script.textContent) return {};
    return JSON.parse(script.textContent);
}
function propsFor(root, id) {
    const props = decodeValue(rawPropsFor(root, id));
    holdCalls(props[HOISTED]);
    return props;
}
export function markerProps(marker) {
    const next = marker.nextElementSibling;
    const script = next?.tagName === "SCRIPT" && next.getAttribute("data-sf-props") === marker.id ? next : null;
    const encoded = script?.textContent ? JSON.parse(script.textContent) : {};
    const props = decodeValue(encoded);
    holdCalls(props[HOISTED]);
    return {
        script,
        props,
        encoded
    };
}
const nesting = new WeakMap();
export function rendersNested(mount, takes) {
    nesting.set(mount, takes ?? null);
}
export function nestsIn(outer, inner) {
    return outer !== undefined && inner !== undefined && outer.mount === inner.mount && nesting.has(outer.mount);
}
function startsOther(at) {
    if (at.tagName === "SF-I") return true;
    return at.tagName === "SF-S" && !at.hasAttribute("data-sf-island") && !at.hasAttribute(CHILDREN_ATTR) && !at.hasAttribute(MARKUP_ATTR);
}
export function owns(root, node) {
    for(let at = node.parentElement; at; at = at.parentElement){
        if (at === root) return true;
        if (startsOther(at)) return false;
    }
    return false;
}
export function owned(root, selector) {
    return Array.from(root.querySelectorAll(selector)).filter((found)=>owns(root, found));
}
export function childrenRegion(el) {
    return owned(el, `sf-s[${CHILDREN_ATTR}], template[${CHILDREN_ATTR}]`)[0] ?? null;
}
export function adoptNodes(to, from) {
    if (from === null || to === from) return;
    const source = from instanceof HTMLTemplateElement ? from.content : from;
    if (source.firstChild === null) return;
    to.replaceChildren(...Array.from(source.childNodes));
}
export function islandChildren(el) {
    const region = childrenRegion(el);
    if (!region) return null;
    return readPieces(region instanceof HTMLTemplateElement ? region.content.childNodes : region.childNodes);
}
export function piecesOf(html) {
    const template = document.createElement("template");
    template.innerHTML = html;
    return readPieces(template.content.childNodes);
}
function timingOf(marker, entry) {
    const around = marker.parentElement?.closest("sf-s[data-sf-when], sf-i");
    const placed = around?.tagName === "SF-S" ? around.getAttribute("data-sf-when") : null;
    return placed ?? entry?.when ?? "load";
}
export function readPieces(nodes) {
    const out = [];
    const list = Array.from(nodes);
    for(let i = 0; i < list.length; i++){
        const node = list[i];
        if (node.nodeType === 3) {
            out.push({
                kind: "text",
                text: node.textContent ?? ""
            });
            continue;
        }
        if (node.nodeType === 8) {
            out.push({
                kind: "comment",
                text: node.data
            });
            continue;
        }
        if (!(node instanceof Element)) continue;
        const moduleId = node.tagName === "SF-I" ? node.getAttribute("data-sf-module") : null;
        if (moduleId === null) {
            const attrs = {};
            for (const attr of Array.from(node.attributes))attrs[attr.name] = attr.value;
            const inner = node instanceof HTMLTemplateElement ? node.content.childNodes : node.childNodes;
            out.push({
                kind: "element",
                node,
                tag: node.tagName.toLowerCase(),
                attrs,
                children: readPieces(inner)
            });
            continue;
        }
        const { script, props, encoded } = markerProps(node);
        if (script && list[i + 1] === script) i++;
        const entry = islands.get(moduleId);
        out.push({
            kind: "island",
            marker: node,
            script,
            moduleId,
            entry,
            props,
            encoded,
            when: timingOf(node, entry),
            ssr: serverRendered(node),
            children: islandChildren(node)
        });
    }
    return out;
}
function prepareNested(entry, el, children) {
    const work = [];
    const need = (inner, when)=>{
        if (inner && nestsIn(entry, inner) && when === "load" && !loaded.has(inner)) work.push(inner.loader().then((mod)=>void loaded.set(inner, mod)));
    };
    for (const marker of Array.from(el.querySelectorAll("sf-i"))){
        const inner = islands.get(marker.getAttribute("data-sf-module") ?? "");
        need(inner, timingOf(marker, inner));
    }
    const walk = (pieces)=>{
        for (const piece of pieces){
            if (piece.kind === "element") walk(piece.children);
            if (piece.kind !== "island") continue;
            need(piece.entry, piece.when);
            if (nestsIn(entry, piece.entry)) work.push(resolveModuleRefs(piece.props));
            if (piece.children) walk(piece.children);
        }
    };
    if (children) walk(children);
    return Promise.all(work);
}
const loaded = new WeakMap();
export function loadedModule(entry) {
    return loaded.get(entry);
}
export function loadModule(entry) {
    return entry.loader().then((mod)=>{
        loaded.set(entry, mod);
        return mod;
    });
}
export function unmarked(html) {
    if (!html.includes(SCHEDULED)) return html;
    const template = document.createElement("template");
    template.innerHTML = html;
    for (const marker of Array.from(template.content.querySelectorAll(`sf-i[${SCHEDULED}]`))){
        marker.removeAttribute(SCHEDULED);
        marker.removeAttribute(MOUNTED);
    }
    return template.innerHTML;
}
export function markRendered(el) {
    el.setAttribute(SCHEDULED, "");
    el.setAttribute(MOUNTED, "");
}
function inParentTree(el, entry) {
    const above = el.parentElement?.closest("sf-i");
    if (!above || !entry || !nesting.has(entry.mount)) return false;
    if (el.parentElement?.closest("sf-s[data-sf-mode]")?.getAttribute("data-sf-mode") === "server") return false;
    if (above.parentElement?.closest("sf-s[data-sf-mode]")?.getAttribute("data-sf-mode") === "server") return false;
    if (!owns(above, el)) return false;
    const outer = islands.get(above.getAttribute("data-sf-module") ?? "");
    if (!outer) return null;
    if (!nestsIn(outer, entry)) return false;
    const takes = nesting.get(entry.mount);
    return takes ? takes(el) : true;
}
export const defineMounter = ()=>undefined;
export function hydrationMismatch(el, detail) {
    const module = el.closest("sf-i")?.getAttribute("data-sf-module") ?? "an island";
    console.error(`sf: ${module} did not hydrate to the server's markup`, ...detail === undefined ? [] : [
        detail
    ]);
}
export function serverRendered(el) {
    return el.hasAttribute(SSR_ATTR);
}
function awaitingAnAncestor(el) {
    const above = el.parentElement?.closest("sf-i");
    return above !== null && above !== undefined && !serverRendered(above) && !above.hasAttribute(MOUNTED);
}
let lastMount = Promise.resolve();
const fresh = new WeakSet();
const mountListeners = new Set();
export function onIslandMount(listener) {
    mountListeners.add(listener);
    return ()=>mountListeners.delete(listener);
}
function heardMount(moduleId, started, failed) {
    if (mountListeners.size === 0) return;
    const ms = performance.now() - started;
    mountListeners.forEach((listener)=>listener(moduleId, ms, failed));
}
function mountNow(entry, moduleId, el, props) {
    const started = performance.now();
    const hydrate = !fresh.has(el) && serverRendered(el);
    fresh.delete(el);
    const island = {
        entry,
        moduleId,
        handle: Promise.resolve(undefined),
        root: undefined,
        gone: false,
        props,
        regions: null,
        children: null,
        markup: null
    };
    const children = islandChildren(el);
    const ready = Promise.all([
        entry.loader(),
        resolveModuleRefs(props),
        prepareNested(entry, el, children)
    ]);
    const turn = lastMount.then(()=>ready);
    island.handle = turn.then(([mod, resolved])=>{
        island.props = resolved;
        return island.gone ? undefined : entry.mount(mod, resolved, el, hydrate, children);
    }).then((value)=>{
        if (island.gone) return undefined;
        island.root = value;
        el.setAttribute(MOUNTED, "");
        heardMount(moduleId, started, false);
        return value;
    }).catch((err)=>{
        console.warn(`sf: mounting ${moduleId} failed`, err);
        heardMount(moduleId, started, true);
        return undefined;
    });
    lastMount = island.handle;
    mounted.set(el, island);
}
export function discard(root) {
    const markers = Array.from(root.querySelectorAll("sf-i"));
    if (root instanceof Element && root.tagName === "SF-I") markers.unshift(root);
    for (const el of markers.reverse()){
        pending.get(el)?.();
        pending.delete(el);
        paused.delete(el);
        endServer(el);
        const island = mounted.get(el);
        if (!island) continue;
        island.gone = true;
        mounted.delete(el);
        if (island.root !== undefined) island.entry.unmount?.(island.root, el);
    }
}
export function release(root) {
    const markers = Array.from(root.querySelectorAll("sf-i"));
    if (root instanceof Element && root.tagName === "SF-I") markers.unshift(root);
    for (const el of markers.reverse()){
        if (pauseServer(el)) {
            paused.add(el);
            continue;
        }
        const island = mounted.get(el);
        if (island && !island.entry.unmount) continue;
        if (island && island.root !== undefined && island.entry.pause?.(island.root, el, true)) {
            paused.add(el);
            continue;
        }
        discard(el);
        el.removeAttribute(SCHEDULED);
        el.removeAttribute(MOUNTED);
    }
}
export function resume(root) {
    const markers = Array.from(root.querySelectorAll("sf-i"));
    if (root instanceof Element && root.tagName === "SF-I") markers.unshift(root);
    const shown = [];
    for (const el of markers){
        if (!paused.delete(el)) continue;
        if (isServerIsland(el)) {
            resumeServer(el);
            continue;
        }
        const island = mounted.get(el);
        const showing = island && island.root !== undefined ? island.entry.pause?.(island.root, el, false) : undefined;
        if (showing instanceof Promise) shown.push(showing);
    }
    return Promise.all(shown).then(()=>{});
}
export function islandState(el) {
    const island = mounted.get(el);
    return island ? {
        props: island.props,
        regions: island.regions,
        children: island.children,
        markup: island.markup
    } : null;
}
export async function patchIsland(el, props, regions = null, children = null, encoded, markup = null) {
    if (isServerIsland(el)) return patchServer(el, props, encoded);
    const island = mounted.get(el);
    if (!island?.entry.patch) return false;
    const handle = await island.handle;
    if (handle === undefined) return false;
    const mod = await island.entry.loader();
    props = await resolveModuleRefs(props);
    island.props = props;
    island.regions = regions;
    island.children = children;
    island.markup = markup;
    island.entry.patch(handle, mod, props, el);
    return true;
}
export function keptBy(el) {
    if (islands.get(el.getAttribute("data-sf-module") ?? "")?.mount === defineMounter) return "morphed";
    return isServerIsland(el) || mounted.get(el)?.entry.patch ? "patched" : "replaced";
}
function schedule(entry, moduleId, el, props) {
    switch(entry.when ?? "load"){
        case "load":
            mountNow(entry, moduleId, el, props);
            return;
        case "visible":
            {
                const observer = new IntersectionObserver((entries)=>{
                    if (entries.some((e)=>e.isIntersecting)) {
                        observer.disconnect();
                        pending.delete(el);
                        mountNow(entry, moduleId, el, props);
                    }
                });
                pending.set(el, ()=>observer.disconnect());
                observer.observe(el);
                return;
            }
        case "idle":
            {
                let off = false;
                const run = ()=>{
                    pending.delete(el);
                    if (!off) mountNow(entry, moduleId, el, props);
                };
                pending.set(el, ()=>{
                    off = true;
                });
                const idle = window.requestIdleCallback;
                if (idle) {
                    idle(run);
                } else {
                    setTimeout(run, 1);
                }
                return;
            }
    }
}
export function timingFired(when, find) {
    if (when === "load") return Promise.resolve();
    if (when === "idle") return new Promise((resolve)=>(globalThis.requestIdleCallback ?? setTimeout)(()=>resolve()));
    return new Promise((resolve)=>{
        const observe = (el)=>{
            if (!el || typeof IntersectionObserver === "undefined") return resolve();
            const observer = new IntersectionObserver((entries)=>{
                if (entries.some((entry)=>entry.isIntersecting)) {
                    observer.disconnect();
                    resolve();
                }
            });
            observer.observe(el);
        };
        const now = find();
        if (now) observe(now);
        else setTimeout(()=>observe(find()));
    });
}
const SCHEDULED = "data-sf-scheduled";
const MOUNTED = "data-sf-mounted";
function islandName(el, props) {
    const key = props[REGION_KEY];
    return typeof key === "string" ? key : el.id;
}
export function mountedIsland(name) {
    return Array.from(document.querySelectorAll(`sf-i[${MOUNTED}]`)).some((el)=>el.id === name || markerProps(el).props[REGION_KEY] === name);
}
export function remount(name) {
    for (const el of Array.from(document.querySelectorAll("sf-i"))){
        if (el.id !== name && markerProps(el).props[REGION_KEY] !== name) continue;
        discard(el);
        el.removeAttribute(SCHEDULED);
        el.removeAttribute(MOUNTED);
        fresh.add(el);
        if (el.parentNode) scan(el.parentNode);
        return;
    }
}
export function scan(root) {
    settlePlaced();
    const orphans = unplaced();
    const streaming = document.querySelector("[data-sf-slot]") !== null;
    for (const el of Array.from(root.querySelectorAll(`sf-i:not([${SCHEDULED}])`))){
        const moduleId = el.getAttribute("data-sf-module");
        if (!moduleId) continue;
        if (awaitingAnAncestor(el)) continue;
        if (inParentTree(el, islands.get(moduleId)) !== false) continue;
        if (el.parentElement?.closest("sf-s[data-sf-mode]")?.getAttribute("data-sf-mode") === "server") {
            el.setAttribute(SCHEDULED, "");
            const raw = {
                ...rawPropsFor(root, el.id) ?? {}
            };
            const keys = awaited(decodeValue(raw[AWAITS] ?? null));
            delete raw[AWAITS];
            afterSettled(el, keys, ()=>{
                el.setAttribute(MOUNTED, "");
                mountServer(el, moduleId, raw);
            });
            continue;
        }
        const entry = islands.get(moduleId);
        if (!entry) {
            if (adapt(moduleId)) continue;
            missing.add(moduleId);
            arm();
            continue;
        }
        const props = propsFor(root, el.id);
        const runs = orphans.get(islandName(el, props));
        if (runs && streaming) continue;
        if (runs) {
            for (const piece of runs)for (const n of piece.nodes)n.remove();
            fresh.add(el);
        }
        el.setAttribute(SCHEDULED, "");
        const placed = el.parentElement?.closest("sf-s[data-sf-when]")?.getAttribute("data-sf-when");
        const keys = awaited(props[AWAITS]);
        delete props[AWAITS];
        afterSettled(el, keys, ()=>schedule(placed ? {
                ...entry,
                when: placed
            } : entry, moduleId, el, props));
    }
}
const AWAITS = "$aw";
function awaited(value) {
    return Array.isArray(value) ? value.map(String) : [];
}
function afterSettled(el, keys, then) {
    if (!keys.some(isPending)) {
        then();
        return;
    }
    let off = false;
    pending.set(el, ()=>{
        off = true;
    });
    void whenSettled(keys).then(()=>{
        if (off) return;
        pending.delete(el);
        then();
    });
}
const missing = new Set();
const entries = new Set();
let loading = 0;
let armed = false;
let contentLoaded = false;
function entriesRan() {
    return contentLoaded || document.readyState === "complete";
}
function report() {
    if (loading > 0 || !entriesRan()) return;
    for (const moduleId of missing){
        if (!islands.has(moduleId) && !deferred.has(moduleId)) console.warn(`sf: no island registered for ${moduleId}`);
    }
    missing.clear();
}
function arm() {
    if (armed) return;
    armed = true;
    if (entriesRan()) {
        queueMicrotask(()=>{
            armed = false;
            report();
        });
        return;
    }
    const run = ()=>{
        if (!armed) return;
        armed = false;
        contentLoaded = true;
        report();
    };
    document.addEventListener("DOMContentLoaded", run, {
        once: true
    });
    window.addEventListener("load", run, {
        once: true
    });
}
export function loadEntry(src) {
    if (entries.has(src)) return;
    entries.add(src);
    loading += 1;
    import(src).then(()=>scan(document)).catch((err)=>{
        entries.delete(src);
        console.warn(`sf: loading ${src} failed`, err);
    }).finally(()=>{
        loading -= 1;
        report();
    });
}
const filling = new WeakSet();
export function boot() {
    const g = globalThis;
    g.__sf = Object.assign(g.__sf ?? {}, {
        script: loadMarkedScript
    });
    const run = ()=>{
        scan(document);
        loadDeclaredScripts(document);
    };
    adopt();
    adoptLocale();
    adoptCatalog();
    enableEmbeds();
    enablePwa();
    if (document.readyState === "loading") {
        document.addEventListener("DOMContentLoaded", run, {
            once: true
        });
    } else {
        run();
    }
    if (!filling.has(document)) {
        filling.add(document);
        document.addEventListener("sf:fill", run);
    }
}
const CSS_MARK = "data-sf-css";
export function applyStyles(hrefs, timeout = 2000) {
    return addStyles(hrefs, timeout).then(()=>pruneStyles(hrefs));
}
export function addStyles(hrefs, timeout = 2000) {
    const head = document.head;
    const held = new Set(Array.from(head.querySelectorAll(`link[${CSS_MARK}]`)).map((link)=>link.href));
    const pending = [];
    for (const href of hrefs){
        if (held.has(new URL(href, location.href).href)) continue;
        const link = document.createElement("link");
        link.rel = "stylesheet";
        link.setAttribute(CSS_MARK, "");
        link.href = href;
        pending.push(new Promise((done)=>{
            const settle = ()=>done();
            link.addEventListener("load", settle, {
                once: true
            });
            link.addEventListener("error", settle, {
                once: true
            });
            setTimeout(settle, timeout);
        }));
        head.appendChild(link);
    }
    return pending.length === 0 ? Promise.resolve() : Promise.all(pending).then(()=>undefined);
}
export function pruneStyles(hrefs) {
    const wanted = new Set(hrefs.map((href)=>new URL(href, location.href).href));
    for (const link of Array.from(document.head.querySelectorAll(`link[${CSS_MARK}]`))){
        if (!wanted.has(link.href)) link.remove();
    }
}
//# sourceMappingURL=boot.js.map
