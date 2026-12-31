import { loadMarkedScript } from "./script.js";
import { addStyles, discard, keptBy, loadEntry, mountedIsland, owned, patchIsland, pruneStyles, release, remount, resume, scan } from "./boot.js";
import { filledPlaces, placedPieces, recordFilled } from "./places.js";
import { addCatalog, catalog, currentLocale, currentLocales, setLocale } from "./locale.js";
import { linesOf, parseRow } from "./reader.js";
import { CHILDREN_ATTR, childrenOf, escapeKey, markupOf, nodeToHtml, PLACED_ATTR, PLACED_END, PLACED_ISLAND, PLACED_OPEN, PLACED_TO, propsScript, regionSources, renderSegment, subtreeAt } from "./render.js";
import { parsed, previousMarker, previousRegion, readyRecords, recordMarker, recordMorphed, recordWritten } from "./rendered.js";
import { morphElement, morphNodes } from "./server.js";
import { contribute, restore, retain, take, transaction } from "./store.js";
let current = null;
const ids = {
    next: 0
};
function moduleOf(key) {
    const q = key.indexOf("?");
    const bare = q === -1 ? key : key.slice(0, q);
    const at = bare.lastIndexOf("@");
    return at !== -1 && currentLocales().includes(bare.slice(at + 1)) ? bare.slice(0, at) : bare;
}
function findRegion(key) {
    const open = `sf-g:${escapeKey(key)}`;
    const walker = document.createTreeWalker(document.documentElement.parentNode ?? document, NodeFilter.SHOW_COMMENT);
    let start = null;
    let depth = 0;
    for(let node = walker.nextNode(); node; node = walker.nextNode()){
        const text = node.data;
        if (!start) {
            if (text === open) start = node;
        } else if (text.startsWith("sf-g:")) {
            depth++;
        } else if (text === "/sf-g") {
            if (depth === 0) return {
                start,
                end: node
            };
            depth--;
        }
    }
    return null;
}
function discardRegion(region) {
    for(let n = region.start.nextSibling; n && n !== region.end; n = n.nextSibling){
        if (n instanceof Element) discard(n);
    }
}
function writeMarkup(el, html) {
    const unsafe = el.setHTMLUnsafe;
    if (typeof unsafe === "function") unsafe.call(el, html);
    else el.innerHTML = html;
    const root = el instanceof HTMLTemplateElement ? el.content : el;
    liftPlaced(root);
    recordWritten(Array.from(root.childNodes));
}
function removePiece(piece) {
    for (const n of piece.nodes){
        if (n instanceof Element) discard(n);
        n.remove();
    }
}
const contested = [];
function liftPlaced(root) {
    const held = Array.from(root.querySelectorAll(`template[${PLACED_ATTR}]`));
    if (held.length === 0) return;
    const mounted = new Set(held.map((t)=>t.getAttribute(PLACED_ISLAND)).filter((island)=>island !== null && mountedIsland(island)));
    const keys = new Set(held.map((t)=>t.getAttribute(PLACED_ATTR) ?? ""));
    const before = placedPieces();
    for (const piece of before)if (keys.has(piece.key) && !(piece.island !== null && mounted.has(piece.island))) removePiece(piece);
    const placedBefore = new Set(before.flatMap((p)=>p.nodes));
    let run = "";
    let end = null;
    for (const t of held){
        const key = t.getAttribute(PLACED_ATTR) ?? "";
        const island = t.getAttribute(PLACED_ISLAND);
        const to = t.getAttribute(PLACED_TO);
        const opens = JSON.stringify([
            key,
            island,
            to
        ]);
        if (end === null || opens !== run) {
            const open = document.createElement("template");
            open.setAttribute(PLACED_OPEN, key);
            if (island !== null) open.setAttribute(PLACED_ISLAND, island);
            if (to !== null) open.setAttribute(PLACED_TO, to);
            end = document.createElement("template");
            end.setAttribute(PLACED_END, "");
            document.body.append(open, end);
            run = opens;
        }
        document.body.insertBefore(t.content, end);
        t.remove();
    }
    for (const island of mounted){
        const now = placedPieces().filter((p)=>p.island === island);
        contested.push({
            island,
            fresh: now.filter((p)=>!placedBefore.has(p.nodes[0])),
            old: now.filter((p)=>placedBefore.has(p.nodes[0]))
        });
    }
}
function settleContested() {
    for (const { island, fresh, old } of contested.splice(0)){
        const loser = mountedIsland(island) ? fresh : old;
        for (const piece of loser)removePiece(piece);
    }
}
function sweepPlaced() {
    settleContested();
    for (const piece of placedPieces())if (!findRegion(piece.key)) removePiece(piece);
}
function remountDisplaced(before, places) {
    const now = placedPieces();
    const islands = new Set();
    for (const piece of before){
        if (piece.island === null || piece.nodes[0].isConnected || !findRegion(piece.key)) continue;
        if (now.some((p)=>p.key === piece.key && p.island === piece.island)) continue;
        islands.add(piece.island);
    }
    for (const [island, elements] of places){
        if (before.some((p)=>p.island === island)) continue;
        if (elements.some((el)=>!el.isConnected) && mountedIsland(island)) islands.add(island);
    }
    for (const island of islands)remount(island);
}
function regionNodes(region) {
    const nodes = [];
    for(let n = region.start; n; n = n.nextSibling){
        nodes.push(n);
        if (n === region.end) break;
    }
    return nodes;
}
function replaceRegion(region, html) {
    const parent = region.start.parentNode;
    if (!(parent instanceof Element)) return false;
    const template = document.createElement("template");
    writeMarkup(template, html);
    const anchor = region.end.nextSibling;
    discardRegion(region);
    for (const n of regionNodes(region))parent.removeChild(n);
    parent.insertBefore(template.content, anchor);
    return true;
}
function fillSlot(slot, node, seg) {
    const el = document.querySelector(`[data-sf-slot="${slot}"]`);
    if (!el) return;
    ids.segment = "";
    const template = document.createElement("template");
    writeMarkup(template, seg === null ? nodeToHtml(node, ids) : renderSegment(node, seg, ids));
    discard(el);
    el.replaceWith(template.content);
}
function segmentOfSlot(seg, slot) {
    if (seg.s === slot) return seg;
    for (const child of seg.c){
        const found = segmentOfSlot(child, slot);
        if (found !== null) return found;
    }
    return null;
}
function pendingOf(node, slot) {
    if (node.kind === "pending") return node.slot === slot ? node : null;
    if (node.kind === "seq" || node.kind === "client") {
        for (const child of node.children){
            const found = pendingOf(child, slot);
            if (found) return found;
        }
    }
    return null;
}
const fallbacks = new WeakMap();
function removeChild(old) {
    const region = findRegion(old.k);
    if (region) {
        const parent = region.start.parentNode;
        discardRegion(region);
        let node = region.start;
        while(node){
            const next = node.nextSibling;
            node.parentNode?.removeChild(node);
            if (node === region.end) break;
            node = next;
        }
        if (parent instanceof Element && parent.hasAttribute("data-sf-name")) {
            discard(parent);
            writeMarkup(parent, fallbacks.get(parent) ?? "");
        }
        return true;
    }
    if (old.s === undefined) return false;
    const el = document.querySelector(`[data-sf-slot="${old.s}"]`);
    if (!el) return false;
    discard(el);
    el.remove();
    return true;
}
function namedSlotOf(region, name) {
    const island = islandOf(region);
    if (!island) {
        for(let n = region.start.nextSibling; n && n !== region.end; n = n.nextSibling){
            if (!(n instanceof Element)) continue;
            const found = n.matches(`sf-s[data-sf-name="${name}"]`) ? [
                n
            ] : Array.from(n.querySelectorAll(`sf-s[data-sf-name="${name}"]`));
            for (const slot of found){
                const above = slot.parentElement?.closest("sf-i");
                if (!above || !isBetween(above, region)) return slot;
            }
        }
        return null;
    }
    return owned(island.el, `sf-s[data-sf-name="${name}"]`)[0] ?? null;
}
const held = new Map();
let heldLimit = 10;
let holding = false;
let stepping = false;
let revealing = [];
const scrolls = new Map();
let entry = "";
let entries = 0;
function newEntry() {
    return `${Date.now().toString(36)}.${(entries++).toString(36)}`;
}
function entryOf(state) {
    const id = state !== null && typeof state === "object" ? state.sfEntry : undefined;
    return typeof id === "string" ? id : null;
}
function adoptEntry() {
    const state = history.state;
    const id = entryOf(state);
    if (id !== null) return id;
    const fresh = newEntry();
    history.replaceState({
        ...state !== null && typeof state === "object" ? state : {},
        sfEntry: fresh
    }, "");
    return fresh;
}
function leave() {
    scrolls.set(entry, {
        x: window.scrollX,
        y: window.scrollY
    });
}
function dropHeld(entry) {
    for (const node of entry.nodes)if (node instanceof Element) discard(node);
}
function clearHeld() {
    for (const entry of held.values())dropHeld(entry);
    held.clear();
}
function holdRegion(key, region, seg) {
    const nodes = regionNodes(region);
    for (const node of nodes)if (node instanceof Element) release(node);
    for (const node of nodes)node.parentNode?.removeChild(node);
    const before = held.get(key);
    if (before) dropHeld(before);
    held.delete(key);
    held.set(key, {
        nodes,
        seg,
        seeds: take(segmentKeys(seg)),
        state: sessionState()
    });
    while(held.size > heldLimit){
        const [oldest, entry] = held.entries().next().value;
        dropHeld(entry);
        held.delete(oldest);
    }
}
function takeHeld(key) {
    const entry = held.get(key);
    if (!entry) return null;
    held.delete(key);
    if (entry.state === sessionState()) return entry;
    dropHeld(entry);
    for (const [other, rest] of held){
        if (rest.state === entry.state) {
            dropHeld(rest);
            held.delete(other);
        }
    }
    return null;
}
function holdAndReplace(old, region, node, seg) {
    const parent = region.start.parentNode;
    if (!(parent instanceof Element)) return false;
    const back = takeHeld(seg.k);
    const anchor = region.end.nextSibling;
    holdRegion(old.k, region, old);
    if (!back) {
        const template = document.createElement("template");
        writeMarkup(template, renderSegment(node, seg, ids));
        parent.insertBefore(template.content, anchor);
        return true;
    }
    for (const n of back.nodes)parent.insertBefore(n, anchor);
    restore(back.seeds);
    for (const n of back.nodes)if (n instanceof Element) revealing.push(resume(n));
    if (renderedSame(back.seg, seg) && settleIslands(seg.k, node, seg)) return true;
    return morphStatic(seg.k, node, seg, false, "kept");
}
function topMarkers(nodes) {
    const out = [];
    for (const n of nodes){
        if (!(n instanceof Element)) continue;
        const found = n.tagName === "SF-I" ? [
            n
        ] : Array.from(n.querySelectorAll("sf-i"));
        for (const el of found){
            const above = el.parentElement?.closest("sf-i");
            if (!above || !nodes.some((root)=>root === above || root.contains(above))) out.push(el);
        }
    }
    return out;
}
function settleIslands(key, node, seg) {
    const region = findRegion(key);
    if (!region) return false;
    const template = document.createElement("template");
    writeMarkup(template, renderSegment(node, seg, ids));
    const live = topMarkers(regionNodes(region));
    const fresh = topMarkers(Array.from(template.content.childNodes));
    if (live.length !== fresh.length || live.some((el, i)=>el.getAttribute("data-sf-module") !== fresh[i].getAttribute("data-sf-module"))) return false;
    const sources = regionSources(node, ids);
    const hooks = {
        nested: (current, next)=>takeIsland(current, next, sources, hooks),
        values: "kept"
    };
    live.forEach((el, i)=>takeIsland(el, fresh[i], sources, hooks));
    return true;
}
function renderedSame(a, b) {
    if (a.k !== b.k || a.d === undefined || a.d !== b.d || a.c.length !== b.c.length) return false;
    return a.c.every((child, i)=>child.n === b.c[i].n && renderedSame(child, b.c[i]));
}
function replaceChild(old, node, seg) {
    const html = ()=>seg === null ? nodeToHtml(node, ids) : renderSegment(node, seg, ids);
    const region = findRegion(old.k);
    if (region && seg !== null && (holding || stepping && held.has(seg.k))) return holdAndReplace(old, region, node, seg);
    if (region) return replaceRegion(region, html());
    if (old.s === undefined) return false;
    const el = document.querySelector(`[data-sf-slot="${old.s}"]`);
    if (!el) return false;
    const template = document.createElement("template");
    writeMarkup(template, html());
    discard(el);
    el.replaceWith(template.content);
    return true;
}
function islandOf(region) {
    for(let n = region.start.nextSibling; n && n !== region.end; n = n.nextSibling){
        if (n instanceof Element && n.tagName === "SF-I") {
            const next = n.nextSibling;
            const script = next instanceof Element && next.tagName === "SCRIPT" && next.getAttribute("data-sf-props") === n.id ? next : null;
            return {
                el: n,
                script
            };
        }
    }
    return null;
}
function patchProps(region, node) {
    if (node.kind !== "client") return true;
    const island = islandOf(region);
    if (!island) return true;
    if (keptBy(island.el) === "replaced") return false;
    const json = propsScript(node);
    const children = childrenOf(node, ids);
    const markup = markupOf(node, ids);
    if (island.script?.textContent === json && children === null && markup === null) return true;
    if (island.script) island.script.textContent = json;
    void patchIsland(island.el, node.props, regionSources(node, ids), children, node.encoded, markup);
    return true;
}
function diff(oldSeg, newSeg, newNode, force, keep) {
    const swap = ()=>replaceChild(oldSeg, newNode, newSeg);
    const paired = moduleOf(oldSeg.k) === moduleOf(newSeg.k);
    const same = paired && oldSeg.d !== undefined && oldSeg.d === newSeg.d;
    const morphs = keep && paired && (newNode.kind === "client" || !newSeg.keep?.length);
    let key = oldSeg.k;
    if (oldSeg.k !== newSeg.k) {
        const root = oldSeg === current;
        if (!same && morphs && !root && newNode.kind !== "client" && morphStatic(oldSeg.k, newNode, newSeg)) return true;
        if (!same && !morphs) {
            if (!root && replaceChild(oldSeg, newNode, newSeg)) return true;
            if (!paired) return false;
        }
        const region = findRegion(oldSeg.k);
        if (!region) return false;
        region.start.data = `sf-g:${escapeKey(newSeg.k)}`;
        key = newSeg.k;
    }
    const named = newSeg.c.every((c)=>c.n !== undefined) && oldSeg.c.every((c)=>c.n !== undefined);
    if (!named && oldSeg.c.length !== newSeg.c.length) return swap();
    let morphAfter = false;
    if (newNode.kind === "client") {
        if (!same) {
            const region = findRegion(key);
            if (region && !patchProps(region, newNode)) return swap();
        }
    } else if (staticChanged(oldSeg, newSeg, same, force)) {
        if (newSeg.c.length === 0) return morphStatic(key, newNode, newSeg) || swap();
        morphAfter = true;
    }
    const untouched = newSeg.keep ?? [];
    const carried = [];
    if (named) {
        for (const oldChild of oldSeg.c){
            if (newSeg.c.some((c)=>c.n === oldChild.n)) continue;
            if (untouched.includes(oldChild.n ?? "")) {
                carried.push(oldChild);
                continue;
            }
            if (!removeChild(oldChild)) return false;
        }
    }
    for(let i = 0; i < newSeg.c.length; i++){
        const newChild = newSeg.c[i];
        const oldChild = named ? oldSeg.c.find((c)=>c.n === newChild.n) : oldSeg.c[i];
        if (!oldChild) {
            const region = findRegion(newSeg.k);
            const slot = region && newChild.n !== undefined ? namedSlotOf(region, newChild.n) : null;
            if (!slot) return false;
            if (!fallbacks.has(slot)) fallbacks.set(slot, slot.innerHTML);
            discard(slot);
            if (newChild.s !== undefined) {
                const pending = pendingOf(newNode, newChild.s);
                if (!pending) return false;
                writeMarkup(slot, nodeToHtml(pending, ids));
            } else {
                writeMarkup(slot, renderSegment(subtreeAt(newNode, newChild.p ?? []), newChild, ids));
            }
            continue;
        }
        if (newChild.s !== undefined) {
            const pending = pendingOf(newNode, newChild.s);
            if (!pending || !replaceChild(oldChild, pending, null)) return false;
            continue;
        }
        if (!diff(oldChild, newChild, subtreeAt(newNode, newChild.p ?? []), force, keep)) return false;
    }
    newSeg.c.push(...carried);
    if (morphAfter) return morphStatic(key, newNode, newSeg, true) || swap();
    return true;
}
function islandRegionsIn(region) {
    const out = new Map();
    for(let n = region.start.nextSibling; n && n !== region.end; n = n.nextSibling){
        if (!(n instanceof Element)) continue;
        const found = n.matches("sf-s[data-sf-island][data-sf-region]") ? [
            n
        ] : [];
        found.push(...Array.from(n.querySelectorAll("sf-s[data-sf-island][data-sf-region]")));
        for (const slot of found){
            const above = slot.parentElement?.closest("sf-i");
            if (above && isBetween(above, region)) continue;
            const key = slot.getAttribute("data-sf-region");
            if (key) out.set(key, slot);
        }
    }
    return out;
}
function isBetween(el, region) {
    for(let n = region.start.nextSibling; n && n !== region.end; n = n.nextSibling){
        if (n === el || n instanceof Element && n.contains(el)) return true;
    }
    return false;
}
function morphStatic(key, node, seg, slotsSettled = false, values) {
    const region = findRegion(key);
    if (!region) return false;
    const parent = region.start.parentNode;
    if (!(parent instanceof Element)) return false;
    const template = document.createElement("template");
    writeMarkup(template, renderSegment(node, seg, ids));
    const kept = islandRegionsIn(region);
    const sources = regionSources(node, ids);
    const old = regionNodes(region);
    const fresh = Array.from(template.content.childNodes);
    const before = previousRegion(region.start);
    const hooks = {
        nested: (current, next)=>takeIsland(current, next, sources, hooks),
        adopt: (found)=>found.startsWith("region:") ? kept.get(found.slice("region:".length)) ?? null : null,
        drop: (node)=>{
            if (node instanceof Element) discard(node);
        },
        opaque: slotsSettled ? isSegmentSlot : undefined,
        values,
        imported: (node)=>recordWritten([
                node
            ])
    };
    morphNodes(parent, old, fresh, region.end.nextSibling, hooks, before);
    recordMorphed(region.start, fresh);
    return true;
}
function isSegmentSlot(el) {
    return el.tagName === "SF-S" && !el.hasAttribute("data-sf-island") && !el.hasAttribute(CHILDREN_ATTR);
}
function takeIsland(current, next, sources, hooks) {
    const after = current.nextElementSibling;
    const script = after?.tagName === "SCRIPT" && after.getAttribute("data-sf-props") === current.id ? after : null;
    const wrapper = current.parentElement;
    const regionKey = wrapper?.hasAttribute("data-sf-island") ? wrapper.getAttribute("data-sf-region") : null;
    const source = regionKey === null ? undefined : sources.get(regionKey);
    const kept = source && current.hasAttribute("data-sf-scheduled") ? keptBy(current) : "replaced";
    if (source && kept === "patched") {
        if (script) script.textContent = propsScript(source);
        void patchIsland(current, source.props, source.nested, source.children, source.encoded, source.markup);
        return;
    }
    if (source && kept === "morphed") {
        if (script) script.textContent = propsScript(source);
        const written = previousMarker(current);
        morphNodes(current, Array.from(current.childNodes), Array.from(next.childNodes), null, hooks, written === null ? null : parsed(written));
        recordMarker(current, next.innerHTML);
        return;
    }
    const wanted = next.nextElementSibling;
    discard(current);
    const imported = document.importNode(next, true);
    current.replaceWith(imported);
    recordWritten([
        imported
    ]);
    if (script && wanted?.tagName === "SCRIPT") morphElement(script, wanted, hooks);
}
function staticChanged(oldSeg, newSeg, same, force) {
    const known = oldSeg.d !== undefined && newSeg.d !== undefined;
    if (newSeg.c.length === 0) return known ? !same : force;
    return oldSeg.n !== undefined && known && !same;
}
function interceptChild(seg) {
    if (seg.keep?.includes("content")) {
        return seg.c.find((c)=>c.n !== undefined && !seg.keep?.includes(c.n)) ?? null;
    }
    for (const child of seg.c){
        const found = interceptChild(child);
        if (found !== null) return found;
    }
    return null;
}
function interceptSlot(seg) {
    return interceptChild(seg)?.n ?? null;
}
let openSlot = null;
let beneath = null;
function headNow() {
    const rows = [];
    let open = false;
    for (const node of Array.from(document.head.childNodes)){
        if (node.nodeType === 8) {
            if (node.textContent === "sf-head") open = true;
            else if (node.textContent === "/sf-head") break;
        } else if (open && node.nodeType === 1 && !node.hasAttribute("data-sf-script")) {
            const el = node;
            rows.push({
                tag: el.localName,
                attrs: Array.from(el.attributes, (a)=>[
                        a.name,
                        a.value
                    ]),
                children: el.textContent || undefined
            });
        }
    }
    const description = document.head.querySelector('meta[name="description"]')?.getAttribute("content") ?? undefined;
    return {
        title: document.title,
        description,
        head: rows
    };
}
function closeIntercept(path) {
    if (openSlot === null || beneath === null || path !== documentPath || !current) return false;
    const child = interceptChild(current);
    if (child) removeChild(child);
    current = beneath.segments;
    retain(segmentKeys(current));
    applyHead(beneath.head);
    openSlot = null;
    beneath = null;
    currentPath = documentPath;
    setAddress(currentPath, documentRoute);
    return true;
}
let currentPath = "";
let documentPath = "";
let documentRoute = null;
let address = null;
let addressAt = "";
const addressListeners = new Set();
function servedRoute() {
    return document.head.querySelector('meta[name="sf-route"]')?.getAttribute("content") ?? null;
}
function paramsOf(pattern, path) {
    const params = {};
    const wanted = pattern.split("/").filter((part)=>part !== "");
    const given = path.split("/").filter((part)=>part !== "");
    for(let i = 0; i < wanted.length; i++){
        const part = wanted[i];
        if (part.startsWith("{*") && part.endsWith("}")) {
            params[part.slice(2, -1)] = given.slice(i).map(decodeSegment).join("/");
            return params;
        }
        const segment = given[i];
        if (segment === undefined) return {};
        if (part.startsWith("{") && part.endsWith("}")) params[part.slice(1, -1)] = decodeSegment(segment);
        else if (part !== segment) return {};
    }
    return given.length === wanted.length ? params : {};
}
function decodeSegment(segment) {
    try {
        return decodeURIComponent(segment);
    } catch  {
        return segment;
    }
}
function addressOf(pathAndSearch, pattern) {
    const cut = pathAndSearch.indexOf("?");
    let path = cut === -1 ? pathAndSearch : pathAndSearch.slice(0, cut);
    const tag = currentLocale();
    if (tag && (path === `/${tag}` || path.startsWith(`/${tag}/`))) path = path.slice(tag.length + 1) || "/";
    const query = {};
    new URLSearchParams(cut === -1 ? "" : pathAndSearch.slice(cut)).forEach((value, name)=>{
        query[name] = value;
    });
    return {
        path,
        query,
        params: pattern === null ? {} : paramsOf(pattern, path)
    };
}
function setAddress(pathAndSearch, pattern) {
    address = addressOf(pathAndSearch, pattern);
    addressAt = pathAndSearch;
    addressListeners.forEach((listener)=>listener());
}
export function currentAddress() {
    const at = `${window.location.pathname}${window.location.search}`;
    if (address === null || addressAt !== at) {
        address = addressOf(at, servedRoute());
        addressAt = at;
    }
    return address;
}
export function subscribeAddress(listener) {
    addressListeners.add(listener);
    return ()=>{
        addressListeners.delete(listener);
    };
}
function sameVersion(version) {
    const ours = typeof document === "undefined" ? null : document.head.querySelector('meta[name="sf-version"]')?.getAttribute("content") ?? null;
    return version === null || ours === null || version === ours;
}
let documentSidecar = false;
let pendingAnchor = null;
let clickedAnchor = null;
const pendingWatchers = new Set();
function showPending(anchor) {
    if (anchor === pendingAnchor) return;
    pendingAnchor?.removeAttribute("data-sf-pending");
    pendingAnchor = anchor;
    anchor?.setAttribute("data-sf-pending", "");
    for (const watcher of Array.from(pendingWatchers))watcher();
}
export function pendingLink() {
    return pendingAnchor;
}
export function subscribePendingLink(watcher) {
    pendingWatchers.add(watcher);
    return ()=>{
        pendingWatchers.delete(watcher);
    };
}
export function applyHead(head) {
    for (const script of head.scripts ?? [])loadMarkedScript(script);
    if (head.theme !== undefined) setRootAttribute("data-sf-theme", head.theme);
    if (head.scheme !== undefined) setRootAttribute("data-sf-scheme", head.scheme);
    if (head.forced !== undefined) setRootAttribute("data-sf-theme-forced", head.forced ? "" : null);
    if (head.title !== undefined) document.title = head.title;
    if (head.description !== undefined) {
        let meta = document.head.querySelector('meta[name="description"]');
        if (!meta) {
            meta = document.createElement("meta");
            meta.setAttribute("name", "description");
            document.head.appendChild(meta);
        }
        meta.setAttribute("content", head.description);
    }
    if (head.head !== undefined) applyHeadRows(head.head);
}
function headElementKey(el) {
    return JSON.stringify([
        el.localName,
        Array.from(el.attributes, (a)=>[
                a.name,
                a.value
            ]).sort(),
        el.textContent
    ]);
}
function applyHeadRows(rows) {
    const held = [];
    let close = null;
    let open = false;
    for (const node of Array.from(document.head.childNodes)){
        if (node.nodeType === 8) {
            if (node.textContent === "sf-head") open = true;
            else if (node.textContent === "/sf-head") {
                close = node;
                break;
            }
        } else if (open && node.nodeType === 1 && !node.hasAttribute("data-sf-script")) {
            held.push(node);
        }
    }
    if (!close) return;
    const keys = held.map(headElementKey);
    for (const row of rows){
        const el = document.createElement(row.tag);
        for (const [name, value] of row.attrs)el.setAttribute(name, value);
        if (row.children !== undefined) el.textContent = row.children;
        const at = keys.indexOf(headElementKey(el));
        if (at === -1) document.head.insertBefore(el, close);
        else {
            keys.splice(at, 1);
            held.splice(at, 1);
        }
    }
    for (const el of held)el.remove();
}
function setRootAttribute(name, value) {
    if (value === null) document.documentElement.removeAttribute(name);
    else document.documentElement.setAttribute(name, value);
}
async function eagerOf(rows) {
    let tree = null;
    const eager = {
        heads: [],
        seeds: [],
        locale: null,
        catalog: null,
        entry: null,
        styles: []
    };
    for(;;){
        const { done, value: line } = await rows.next();
        if (done) return null;
        const row = parseRow(line);
        switch(row.tag){
            case "V":
                if (!sameVersion(row.version)) return null;
                break;
            case "N":
                tree = row.tree;
                break;
            case "H":
                eager.heads.push(row.head);
                break;
            case "T":
                eager.seeds.push(row.contributions);
                break;
            case "L":
                eager.locale = row.locale;
                break;
            case "E":
                eager.entry = row.entry;
                break;
            case "C":
                eager.styles = row.styles;
                break;
            case "D":
                eager.catalog = row.catalog;
                break;
            case "A":
                eager.notice = row.notice;
                break;
            case "G":
                return tree === null ? null : {
                    ...eager,
                    tree,
                    segments: row.segments
                };
            case "S":
                return null;
        }
    }
}
function applyEager(eager, force, keep) {
    if (!current) return false;
    readyRecords();
    transaction(()=>{
        for (const list of eager.seeds)contribute(list);
    });
    const before = placedPieces();
    recordFilled(before);
    const places = filledPlaces();
    if (!diff(current, eager.segments, eager.tree, force, keep)) return false;
    sweepPlaced();
    remountDisplaced(before, places);
    const under = openSlot === null ? {
        segments: current,
        head: headNow()
    } : beneath;
    current = eager.segments;
    retain(segmentKeys(current));
    documentSidecar = false;
    openSlot = interceptSlot(eager.segments);
    beneath = openSlot === null ? null : under;
    for (const head of eager.heads)applyHead(head);
    if (!eager.heads.some((head)=>head.head !== undefined)) applyHeadRows([]);
    if (eager.locale !== null) {
        if (eager.catalog !== null) addCatalog(eager.locale, eager.catalog);
        setLocale(eager.locale);
    }
    if (eager.entry !== null) loadEntry(eager.entry);
    scan(document);
    watchLinks(document);
    return true;
}
function segmentKeys(seg) {
    const out = [
        seg.k
    ];
    for (const child of seg.c)out.push(...segmentKeys(child));
    return out;
}
let generation = 0;
async function drain(rows, segments, gen) {
    try {
        for await (const line of rows){
            if (gen !== generation) return;
            const row = parseRow(line);
            if (row.tag === "S") {
                const seg = segmentOfSlot(segments, row.slot);
                if (seg) seg.c = row.segments;
                fillSlot(row.slot, row.node, seg);
                scan(document);
                watchLinks(document);
                document.dispatchEvent(new CustomEvent("sf:fill", {
                    detail: row.slot
                }));
            } else if (row.tag === "H") {
                applyHead(row.head);
            } else if (row.tag === "T") {
                contribute(row.contributions);
            }
        }
    } catch (err) {
        console.warn("sf: a streamed payload stopped applying", err);
    }
}
class Feed {
    lines = [];
    done = false;
    state = "";
    at = 0;
    ok;
    unreachable = false;
    status = 0;
    route = null;
    trace = null;
    settle = ()=>{};
    waiters = [];
    constructor(){
        this.ok = new Promise((resolve)=>{
            this.settle = resolve;
        });
    }
    open(ok) {
        this.settle(ok);
    }
    push(line) {
        this.lines.push(line);
        this.wake();
    }
    finish() {
        this.done = true;
        this.at = performance.now();
        this.settle(false);
        this.wake();
    }
    wake() {
        const waiting = this.waiters;
        this.waiters = [];
        for (const wake of waiting)wake();
    }
    async whole() {
        while(!this.done){
            await new Promise((resolve)=>this.waiters.push(resolve));
        }
    }
    async *read() {
        for(let i = 0;; i++){
            while(i >= this.lines.length){
                if (this.done) return;
                await new Promise((resolve)=>this.waiters.push(resolve));
            }
            yield this.lines[i];
        }
    }
}
function fetchFeed(url, headers) {
    const feed = new Feed();
    void (async ()=>{
        let res;
        try {
            res = await fetch(payloadUrl(url), {
                headers
            });
            feed.status = res.status;
            feed.route = res.headers.get("x-sf-route");
            feed.trace = res.headers.get("x-sf-trace");
            const payload = res.ok || (res.headers.get("content-type") ?? "").includes("x-sf-payload");
            feed.open(payload);
            if (!payload) return;
            for await (const line of linesOf(res))feed.push(line);
        } catch  {
            if (!res) feed.unreachable = true;
        } finally{
            feed.finish();
        }
    })();
    return feed;
}
const cache = new Map();
let cacheMs = 30_000;
function fresh(feed) {
    return (!feed.done || performance.now() - feed.at < cacheMs) && feed.state === sessionState();
}
const STATE_COOKIE = "sf_state=";
function sessionState() {
    if (typeof document === "undefined" || typeof document.cookie !== "string") return "";
    for (const part of document.cookie.split(";")){
        const cookie = part.trim();
        if (cookie.startsWith(STATE_COOKIE)) return cookie.slice(STATE_COOKIE.length);
    }
    return "";
}
function askFor(options) {
    if (options.full) return {
        from: null,
        into: null
    };
    if (options.into) return {
        from: documentPath,
        into: options.into
    };
    return {
        from: currentPath,
        into: null
    };
}
function askOf(anchor) {
    const keep = anchor.getAttribute("data-sf-keep");
    const transition = anchor.getAttribute("data-sf-transition");
    const activity = anchor.getAttribute("data-sf-activity");
    return {
        full: anchor.hasAttribute("data-sf-full"),
        into: anchor.getAttribute("data-sf-into") ?? undefined,
        keep: keep === null ? undefined : keep !== "false",
        transition: transition === null ? undefined : transition !== "none",
        activity: activity === null ? undefined : activity !== "none"
    };
}
function headersOf(ask) {
    const headers = {};
    if (ask.from !== null) headers["x-sf-from"] = ask.from;
    if (ask.into !== null) headers["x-sf-into"] = ask.into;
    const held = currentLocale();
    if (held && catalog(held) !== null) headers["x-sf-catalog"] = held;
    return headers;
}
let fallbackTransitions = false;
let fallbackActivity = false;
async function transitioned(wanted, update) {
    const start = document.startViewTransition;
    const reduced = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (!wanted || typeof start !== "function" || reduced || document.visibilityState === "hidden") {
        await update();
        return;
    }
    await start.call(document, update).updateCallbackDone.catch(()=>{});
}
function payloadUrl(url) {
    return `${url.pathname}${url.search}${url.search ? "&" : "?"}__payload`;
}
function cacheKey(url, ask) {
    return `${ask.from ?? ""}|${ask.into ?? ""}|${url.pathname}${url.search}`;
}
function fetchPayload(url, ask) {
    const key = cacheKey(url, ask);
    const feed = fetchFeed(url, headersOf(ask));
    feed.state = sessionState();
    cache.set(key, feed);
    void feed.ok.then((ok)=>{
        if ((!ok || feed.status >= 400) && cache.get(key) === feed) cache.delete(key);
    });
    return feed;
}
function payloadFor(url, ask) {
    const held = cache.get(cacheKey(url, ask));
    if (held && fresh(held)) return held;
    if (held && held.state !== sessionState()) {
        for (const [key, feed] of cache)if (feed.state === held.state) cache.delete(key);
    }
    return fetchPayload(url, ask);
}
let fallbackPrefetch = "hover";
function timingOf(anchor) {
    const own = anchor.getAttribute("data-sf-prefetch");
    return own === "hover" || own === "viewport" || own === "none" ? own : fallbackPrefetch;
}
let watched = new WeakSet();
let viewport = null;
function resetViewport() {
    viewport?.disconnect();
    viewport = null;
    watched = new WeakSet();
}
function watchLinks(root) {
    if (typeof IntersectionObserver !== "function") return;
    viewport ??= new IntersectionObserver((entries)=>{
        for (const entry of entries){
            if (!entry.isIntersecting) continue;
            viewport?.unobserve(entry.target);
            void prefetch(entry.target.getAttribute("href") ?? "", askOf(entry.target));
        }
    });
    for (const anchor of Array.from(root.querySelectorAll("a[href]"))){
        if (watched.has(anchor) || !follows(anchor) || timingOf(anchor) !== "viewport") continue;
        watched.add(anchor);
        viewport.observe(anchor);
    }
}
export async function prefetch(href, options = {}) {
    const url = new URL(href, window.location.href);
    if (url.origin !== window.location.origin) return;
    if (!options.full && !options.into && `${url.pathname}${url.search}` === currentPath) return;
    url.hash = "";
    await payloadFor(url, askFor(options)).whole();
}
export function clearRouterCache() {
    cache.clear();
    clearHeld();
}
export function refresh() {
    if (refreshing) {
        again = true;
        return refreshing;
    }
    refreshing = (async ()=>{
        try {
            do {
                again = false;
                await refreshOnce();
            }while (again)
        } finally{
            refreshing = null;
        }
    })();
    return refreshing;
}
let refreshing = null;
let again = false;
async function refreshOnce() {
    const bail = ()=>window.location.reload();
    if (!current) return bail();
    cache.clear();
    clearHeld();
    const gen = ++generation;
    const feed = fetchFeed(new URL(window.location.href), headersOf({
        from: null,
        into: openSlot
    }));
    if (!await feed.ok) return feed.unreachable ? undefined : bail();
    const rows = feed.read();
    const eager = await eagerOf(rows).catch(()=>null);
    if (gen !== generation) return;
    if (eager) await addStyles(eager.styles);
    if (gen !== generation) return;
    if (!eager || !patch(eager, true, false)) return bail();
    pruneStyles(eager.styles);
    announce();
    announceNotice(eager);
    await drain(rows, eager.segments, gen);
}
function announce() {
    document.dispatchEvent(new CustomEvent("sf:navigate", {
        detail: {
            path: currentPath
        }
    }));
}
function announceNotice(eager) {
    if (eager.notice === undefined) return;
    document.dispatchEvent(new CustomEvent("sf:notice", {
        detail: {
            message: eager.notice
        }
    }));
}
function forget(feed) {
    for (const [key, held] of cache)if (held === feed) cache.delete(key);
}
function patch(eager, force, keep) {
    try {
        const applied = applyEager(eager, force, keep);
        if (!applied) console.warn("sf: the payload could not be patched in place; loading the document instead");
        return applied;
    } catch (err) {
        console.warn("sf: patching the payload threw; loading the document instead", err);
        return false;
    }
}
function scrollToFragment(hash) {
    let id = hash.slice(1);
    try {
        id = decodeURIComponent(id);
    } catch  {}
    const target = id ? document.getElementById(id) ?? Array.from(document.querySelectorAll("a[name]")).find((a)=>a.getAttribute("name") === id) : null;
    if (target) target.scrollIntoView();
    else window.scrollTo(0, 0);
}
const navigationListeners = new Set();
export function onNavigation(listener) {
    navigationListeners.add(listener);
    return ()=>navigationListeners.delete(listener);
}
export async function navigate(href, push = true, options = {}) {
    const started = performance.now();
    const from = clickedAnchor;
    clickedAnchor = null;
    const url = new URL(href, window.location.href);
    const record = (same)=>{
        entry = newEntry();
        if (options.replace || same) history.replaceState({
            sfEntry: entry
        }, "", href);
        else history.pushState({
            sfEntry: entry
        }, "", href);
    };
    if (!options.full && !options.into && `${url.pathname}${url.search}` === currentPath && (url.hash !== "" || !push)) {
        if (push) {
            leave();
            record(url.href === window.location.href);
        }
        if (options.scroll !== false) scrollToFragment(url.hash);
        return;
    }
    const keep = options.keep ?? url.pathname === currentPath.split("?")[0];
    const page = new URL(url.href);
    page.hash = "";
    const gen = ++generation;
    showPending(from);
    const feed = payloadFor(page, askFor(options));
    if (!await feed.ok) {
        if (gen === generation) window.location.assign(href);
        return;
    }
    const rows = feed.read();
    const eager = await eagerOf(rows).catch(()=>null);
    if (eager?.notice !== undefined) forget(feed);
    if (gen !== generation) return;
    if (eager) await addStyles(eager.styles);
    if (gen !== generation) return;
    if (!eager) {
        window.location.assign(href);
        return;
    }
    let applied = false;
    await transitioned(options.transition ?? fallbackTransitions, async ()=>{
        if (gen !== generation) return;
        holding = options.activity ?? fallbackActivity;
        stepping = !push && options.activity === undefined;
        if (push) leave();
        revealing = [];
        try {
            applied = patch(eager, false, keep);
        } finally{
            holding = false;
            stepping = false;
        }
        if (!applied) return;
        pruneStyles(eager.styles);
        if (push) record(false);
        currentPath = `${url.pathname}${url.search}`;
        setAddress(currentPath, feed.route);
        let back;
        if (openSlot === null) {
            documentPath = currentPath;
            documentRoute = feed.route;
            back = push ? undefined : scrolls.get(entry);
            if (options.scroll !== false && !back && (push || url.hash !== "")) scrollToFragment(url.hash);
        }
        markLinks();
        if (back && options.scroll !== false) {
            await Promise.all(revealing);
            if (gen === generation) window.scrollTo(back.x, back.y);
        }
    });
    if (gen !== generation) return;
    if (!applied) {
        window.location.assign(href);
        return;
    }
    showPending(null);
    announce();
    announceNotice(eager);
    const took = performance.now() - started;
    navigationListeners.forEach((listener)=>listener(feed.route, took, feed.trace));
    await drain(rows, eager.segments, gen);
}
export function currentDocumentPath() {
    return documentPath;
}
export function currentAddressPath() {
    return currentPath;
}
function markedAgainst(anchor) {
    const at = anchor.getAttribute("data-sf-current") === "document" ? documentPath : currentPath;
    const cut = at.indexOf("?");
    return cut === -1 ? at : at.slice(0, cut);
}
function markOf(anchor, path) {
    const href = anchor.getAttribute("href");
    if (href === null) return null;
    const prefix = anchor.getAttribute("data-sf-link") === "prefix";
    if (href === path) return prefix ? "true" : "page";
    return prefix && path.startsWith(prefixStart(href)) ? "true" : null;
}
export function prefixStart(href) {
    return href.endsWith("/") && href !== "/" ? href : `${href}/`;
}
export function markLinks(root = document) {
    for (const anchor of Array.from(root.querySelectorAll("a[data-sf-link]"))){
        const mark = markOf(anchor, markedAgainst(anchor));
        if (mark === null) anchor.removeAttribute("aria-current");
        else anchor.setAttribute("aria-current", mark);
    }
}
export function localePath(to, from) {
    const path = from ?? documentPath ?? "";
    const at = path || (typeof window === "undefined" ? "/" : `${window.location.pathname}${window.location.search}`);
    const cut = at.indexOf("?");
    const search = cut === -1 ? "" : at.slice(cut);
    let rest = cut === -1 ? at : at.slice(0, cut);
    const tag = currentLocale();
    if (tag) {
        if (rest === `/${tag}`) rest = "";
        else if (rest.startsWith(`/${tag}/`)) rest = rest.slice(tag.length + 1);
    }
    if (rest === "/") rest = "";
    return `/${to}${rest}${search}`;
}
function follows(anchor) {
    if (anchor.hasAttribute("data-sf-native") || anchor.hasAttribute("download")) return false;
    const target = (anchor.getAttribute("target") ?? "").toLowerCase();
    return target === "" || target === "_self";
}
function linkOf(target) {
    const anchor = target?.closest?.("a[href]") ?? null;
    return anchor && follows(anchor) ? anchor : null;
}
let wired = null;
export function navigates() {
    return typeof document !== "undefined" && wired === document;
}
export function enableNavigation(options = {}) {
    const g = globalThis;
    g.__sf = Object.assign(g.__sf ?? {}, {
        refresh
    });
    if (options.cacheMs !== undefined) cacheMs = options.cacheMs;
    if (options.transitions !== undefined) fallbackTransitions = options.transitions;
    if (options.activity !== undefined) fallbackActivity = options.activity;
    if (options.activityLimit !== undefined) heldLimit = options.activityLimit;
    if (wired === document) {
        if (options.prefetch !== undefined && options.prefetch !== fallbackPrefetch) {
            fallbackPrefetch = options.prefetch;
            resetViewport();
            watchLinks(document);
        }
        return;
    }
    wired = document;
    const sidecar = document.querySelector("script[data-sf-segments]");
    current = sidecar?.textContent ? JSON.parse(sidecar.textContent) : null;
    documentSidecar = current !== null;
    openSlot = null;
    currentPath = `${window.location.pathname}${window.location.search}`;
    documentPath = currentPath;
    documentRoute = servedRoute();
    entry = adoptEntry();
    document.addEventListener("click", (event)=>{
        if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) {
            return;
        }
        const anchor = linkOf(event.target);
        if (!anchor) return;
        const href = anchor.getAttribute("href") ?? "";
        const url = new URL(href, window.location.href);
        if (url.origin !== window.location.origin) return;
        event.preventDefault();
        clickedAnchor = anchor;
        void navigate(url.pathname + url.search + url.hash, true, askOf(anchor));
    });
    fallbackPrefetch = options.prefetch ?? "hover";
    fallbackTransitions = options.transitions ?? false;
    fallbackActivity = options.activity ?? false;
    resetViewport();
    const warm = (event)=>{
        const anchor = linkOf(event.target);
        if (!anchor || timingOf(anchor) !== "hover") return;
        void prefetch(anchor.getAttribute("href") ?? "", askOf(anchor));
    };
    document.addEventListener("mouseover", warm);
    document.addEventListener("focusin", warm);
    document.addEventListener("touchstart", warm, {
        passive: true
    });
    watchLinks(document);
    document.addEventListener("sf:fill", ()=>{
        if (documentSidecar && sidecar?.textContent) current = JSON.parse(sidecar.textContent);
        watchLinks(document);
        markLinks();
    });
    window.addEventListener("popstate", ()=>{
        leave();
        entry = adoptEntry();
        if (closeIntercept(window.location.pathname + window.location.search)) {
            ++generation;
            showPending(null);
            markLinks();
            announce();
            const back = scrolls.get(entry);
            if (back) window.scrollTo(back.x, back.y);
            return;
        }
        void navigate(window.location.pathname + window.location.search + window.location.hash, false);
    });
}
//# sourceMappingURL=navigator.js.map
