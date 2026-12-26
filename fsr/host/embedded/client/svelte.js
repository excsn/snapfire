import { createRawSnippet, getAllContexts, getContext, hydrate, mount as mountSvelte, setContext, unmount } from "svelte";
import { createSubscriber } from "svelte/reactivity";
import { adoptNodes, childrenRegion, discard, hydrationMismatch, islandState, loadedModule, loadModule, markRendered, patchIsland, piecesOf, rendersNested, scan, timingFired, unmarked } from "./boot.js";
import { CHILDREN_ATTR } from "./render.js";
import { morph } from "./server.js";
import { get, set, subscribe } from "./store.js";
import { currentLocale, currentLocales, subscribeLocale } from "./locale.js";
import { linkAttributes } from "./link.js";
import { currentAddress, pendingLink, subscribeAddress, subscribePendingLink } from "./navigator.js";
import { pictureParts } from "./picture.js";
import { embedParts } from "./embed.js";
import { encodeValue } from "./values.js";
const RUNTIME_PROPS = [
    "$h",
    "$k",
    "$s",
    "$sv"
];
const states = new WeakMap();
const opaqueHtml = new WeakMap();
function ownProps(props) {
    const own = {};
    for (const key of Object.keys(props)){
        if (!RUNTIME_PROPS.includes(key)) own[key] = props[key];
    }
    return own;
}
function componentOf(module) {
    const holder = module;
    return holder && holder.default || (module ?? null);
}
const ISLAND = Symbol("sf-island");
const PIECES = Symbol("sf-pieces");
const scopes = new WeakMap();
let childrenTree = null;
export function registerTree(tree) {
    childrenTree = tree;
}
function isMark(piece, text) {
    return piece?.kind === "comment" && (text === undefined || piece.text === text);
}
function treeOf(pieces) {
    return isMark(pieces[0], "[") ? marked(pieces) : plain(pieces);
}
function marked(pieces) {
    const out = [];
    let at = 1;
    while(at < pieces.length && !isMark(pieces[at], "]")){
        const branch = pieces[at].kind === "comment" ? pieces[at].text : "";
        const inner = [];
        let depth = 0;
        for(at++; at < pieces.length; at++){
            const piece = pieces[at];
            if (piece.kind === "comment" && piece.text.startsWith("[")) depth++;
            if (piece.kind === "comment" && piece.text === "]" && depth-- === 0) break;
            inner.push(piece);
        }
        at++;
        out.push(item(branch, inner));
    }
    return out;
}
function item(branch, inner) {
    const element = inner.find((piece)=>piece.kind === "element");
    if (element?.kind === "element") {
        const island = element.children.find((piece)=>piece.kind === "island");
        if (branch === "[0" && island) return treeIsland(island, element.attrs);
        if (branch === "[1") return {
            kind: "element",
            tag: element.tag,
            attrs: element.attrs,
            children: treeOf(element.children)
        };
        if (branch === "[2") return {
            kind: "opaque",
            tag: element.tag,
            attrs: element.attrs,
            html: unmarked(element.node.innerHTML),
            from: element.node
        };
    }
    return {
        kind: "html",
        html: serialised(inner.slice(1, -1))
    };
}
function treeIsland(island, around) {
    const timing = around["data-sf-when"] ?? island.entry?.when ?? "load";
    return {
        kind: "island",
        id: island.marker.id,
        moduleId: island.moduleId,
        region: around["data-sf-region"] ?? null,
        when: around["data-sf-when"] ?? null,
        mode: around["data-sf-mode"] ?? null,
        ssr: island.ssr,
        props: island.props,
        children: island.children ? treeOf(island.children) : null,
        entry: island.entry,
        timing
    };
}
function inTree(island, around) {
    const timing = around["data-sf-when"] ?? island.entry?.when ?? "load";
    return island.entry?.mount === svelteMounter && around["data-sf-mode"] === undefined && !(island.ssr && timing !== "load");
}
function holdsIsland(pieces) {
    return pieces.some((piece)=>piece.kind === "element" && (wrapped(piece) !== null || holdsIsland(piece.children)));
}
function wrapped(piece) {
    if (piece.kind !== "element" || piece.tag !== "sf-s" || !("data-sf-island" in piece.attrs)) return null;
    const island = piece.children.find((child)=>child.kind === "island");
    return island && inTree(island, piece.attrs) ? island : null;
}
function plain(pieces) {
    const out = [];
    let run = [];
    const flush = ()=>{
        if (run.length) out.push({
            kind: "html",
            html: serialised(run)
        });
        run = [];
    };
    for (const piece of pieces){
        if (piece.kind !== "element") {
            run.push(piece);
            continue;
        }
        flush();
        const island = wrapped(piece);
        if (island) out.push(treeIsland(island, piece.attrs));
        else if (holdsIsland(piece.children)) out.push({
            kind: "element",
            tag: piece.tag,
            attrs: piece.attrs,
            children: plain(piece.children)
        });
        else out.push({
            kind: "opaque",
            tag: piece.tag,
            attrs: piece.attrs,
            html: unmarked(piece.node.innerHTML),
            from: piece.node
        });
    }
    flush();
    return out;
}
function serialised(pieces) {
    return pieces.map((piece)=>{
        switch(piece.kind){
            case "text":
                return piece.text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
            case "comment":
                return `<!--${piece.text}-->`;
            case "element":
                return unmarked(piece.node.outerHTML);
            case "island":
                return unmarked(piece.marker.outerHTML + (piece.script?.outerHTML ?? ""));
        }
    }).join("");
}
export function held(given) {
    const around = getContext(PIECES);
    return ()=>given() ?? around?.read() ?? [];
}
export function opaque() {
    const contexts = getAllContexts();
    return (piece)=>(el)=>{
            scopes.set(el, contexts);
            adoptNodes(el, piece.from);
            const before = opaqueHtml.get(el);
            if (before === undefined ? unmarked(el.innerHTML) !== piece.html : before !== piece.html) morph(el, piece.html, before);
            opaqueHtml.set(el, piece.html);
            scan(el);
            return ()=>{
                queueMicrotask(()=>{
                    if (!el.isConnected) {
                        scopes.delete(el);
                        discard(el);
                    }
                });
            };
        };
}
export function nested(piece) {
    const first = piece();
    let marker = null;
    setContext(ISLAND, ()=>marker);
    setContext(PIECES, {
        read: ()=>piece().children ?? []
    });
    let current = first.ssr && first.entry ? componentOf(loadedModule(first.entry)) : null;
    let changed = ()=>{};
    const subscribed = createSubscriber((update)=>{
        changed = update;
        return ()=>{
            changed = ()=>{};
        };
    });
    return {
        get component () {
            subscribed();
            return current;
        },
        get props () {
            return ownProps(piece().props);
        },
        attach: (el)=>{
            marker = el;
            markRendered(el);
            let live = true;
            const entry = first.entry;
            if (!current && entry) {
                void timingFired(first.timing, ()=>marker).then(()=>loadedModule(entry) ?? loadModule(entry)).then((mod)=>{
                    if (!live) return;
                    current = componentOf(mod);
                    changed();
                });
            }
            return ()=>{
                live = false;
                if (marker === el) marker = null;
            };
        }
    };
}
function contextsAbove(el) {
    for(let at = el.parentElement; at; at = at.parentElement){
        const found = scopes.get(at);
        if (found) return found;
    }
    return new Map();
}
function liveProps(state, tree = childrenTree) {
    const read = (key)=>{
        state.track();
        if (key === "children" && state.pieces !== null) return tree ?? undefined;
        return typeof key === "string" ? state.props[key] : undefined;
    };
    const keys = ()=>[
            ...Object.keys(state.props),
            ...state.pieces !== null && tree ? [
                "children"
            ] : []
        ];
    return new Proxy({}, {
        get: (_, key)=>read(key),
        has: (_, key)=>{
            state.track();
            return typeof key === "string" && keys().includes(key);
        },
        ownKeys: ()=>{
            state.track();
            return keys();
        },
        getOwnPropertyDescriptor: (_, key)=>({
                configurable: true,
                enumerable: true,
                value: read(key)
            })
    });
}
export const svelteMounter = (module, props, el, isHydrating, children)=>{
    const state = {
        props: ownProps(props),
        pieces: children ? treeOf(children) : null,
        region: null,
        regionHtml: children ? serialised(children) : null,
        changed: ()=>{},
        track: ()=>{}
    };
    state.track = createSubscriber((update)=>{
        state.changed = update;
        return ()=>{
            state.changed = ()=>{};
        };
    });
    states.set(el, state);
    const context = new Map([
        ...contextsAbove(el),
        [
            ISLAND,
            ()=>el
        ],
        [
            PIECES,
            {
                read: ()=>(state.track(), state.pieces ?? [])
            }
        ]
    ]);
    const options = {
        target: el,
        props: liveProps(state),
        context
    };
    const component = componentOf(module);
    if (isHydrating) {
        try {
            return hydrate(component, {
                ...options,
                recover: false
            });
        } catch (error) {
            if (!(error instanceof Error) || !error.message.includes("hydration_failed")) throw error;
            hydrationMismatch(el, error);
        }
    }
    const served = childrenRegion(el);
    if (served && state.pieces !== null && !state.pieces.some((piece)=>piece.kind === "island" || piece.kind === "element")) {
        options.props = liveProps(state, wholeRegion(served, context, (made)=>state.region = made));
    }
    el.replaceChildren();
    return mountSvelte(component, options);
};
function wholeRegion(served, context, made) {
    return createRawSnippet(()=>({
            render: ()=>`<sf-s ${CHILDREN_ATTR}></sf-s>`,
            setup: (region)=>{
                adoptNodes(region, served);
                scopes.set(region, context);
                made(region);
                scan(region);
            }
        }));
}
rendersNested(svelteMounter, (el)=>{
    const before = el.parentElement?.previousSibling;
    return before?.nodeType === 8 && before.data === "[0";
});
export const sveltePatcher = (_handle, _module, props, el)=>{
    const state = states.get(el);
    if (!state) return;
    state.props = ownProps(props);
    const fresh = islandState(el)?.children ?? null;
    if (fresh !== null && state.region !== null) {
        if (unmarked(state.region.innerHTML) !== fresh) morph(state.region, fresh, state.regionHtml ?? undefined);
        state.regionHtml = fresh;
        scan(state.region);
    } else if (fresh !== null) state.pieces = treeOf(piecesOf(fresh));
    state.changed();
};
export const svelteUnmounter = (handle, el)=>{
    void unmount(handle);
    states.delete(el);
};
export function useStore(key, initial) {
    const current = ()=>get(key) ?? initial;
    return {
        subscribe: (run)=>{
            run(current());
            return subscribe(key, ()=>run(current()));
        },
        set: (value)=>set(key, value),
        update: (fn)=>set(key, fn(current()))
    };
}
function addressStore(read) {
    return {
        subscribe: (run)=>{
            run(read());
            return subscribeAddress(()=>run(read()));
        }
    };
}
export function usePath() {
    return addressStore(()=>currentAddress().path);
}
export function useQuery() {
    return addressStore(()=>currentAddress().query);
}
export function useParams() {
    return addressStore(()=>currentAddress().params);
}
export function useLocale() {
    return {
        subscribe: (run)=>{
            run(currentLocale());
            return subscribeLocale(run);
        }
    };
}
export function useLocales() {
    return {
        subscribe: (run)=>{
            run(currentLocales());
            return subscribeLocale(()=>run(currentLocales()));
        }
    };
}
const LINK = Symbol("sf-link");
export function holdLink(anchor) {
    setContext(LINK, anchor);
}
export function useLinkStatus() {
    const link = getContext(LINK);
    const island = getContext(ISLAND);
    const pending = ()=>{
        const at = pendingLink();
        return at !== null && at === (link ? link() : island?.()?.closest("a") ?? null);
    };
    return {
        subscribe: (run)=>{
            run({
                pending: pending()
            });
            return subscribePendingLink(()=>run({
                    pending: pending()
                }));
        }
    };
}
export function link(options) {
    return linkAttributes(options);
}
export function picture(options) {
    return pictureParts(options);
}
export function embed(options) {
    return embedParts(options);
}
let placed = 0;
export function mount(module, props = {}, _when) {
    return (region)=>{
        const mounted = region.querySelector("sf-i");
        if (mounted) {
            void patchIsland(mounted, props);
        } else {
            const id = `sf-svelte-m${++placed}`;
            const marker = document.createElement("sf-i");
            marker.id = id;
            marker.setAttribute("data-sf-module", module);
            const script = document.createElement("script");
            script.type = "application/json";
            script.setAttribute("data-sf-props", id);
            script.textContent = JSON.stringify(encodeValue(props));
            region.append(marker, script);
            scan(region);
        }
        return ()=>{
            queueMicrotask(()=>{
                if (!region.isConnected) discard(region);
            });
        };
    };
}
export function island(module, props = {}, when) {
    return (element)=>{
        let region = Array.from(element.children).find((child)=>child.tagName === "SF-S" && child.hasAttribute("data-sf-island"));
        const mounted = region?.querySelector("sf-i");
        if (region && mounted) {
            void patchIsland(mounted, props);
        } else {
            region = document.createElement("sf-s");
            region.setAttribute("data-sf-island", "");
            if (when) region.setAttribute("data-sf-when", when);
            const id = `sf-svelte-m${++placed}`;
            const marker = document.createElement("sf-i");
            marker.id = id;
            marker.setAttribute("data-sf-module", module);
            const script = document.createElement("script");
            script.type = "application/json";
            script.setAttribute("data-sf-props", id);
            script.textContent = JSON.stringify(encodeValue(props));
            region.append(marker, script);
            element.append(region);
            scan(region);
        }
        return ()=>{
            queueMicrotask(()=>{
                if (!element.isConnected) discard(element);
            });
        };
    };
}
//# sourceMappingURL=svelte.js.map
