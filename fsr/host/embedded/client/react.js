import * as ReactModule from "react";
import { cloneElement, createContext, createElement, Fragment, isValidElement, lazy, Suspense, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, version } from "react";
import { createRoot, hydrateRoot } from "react-dom/client";
import { adoptNodes, childrenRegion, hydrationMismatch, release, unmarked, islandState, loadedModule, loadModule, markerProps, markRendered, owned, patchIsland, piecesOf, readPieces, registeredIslands, rendersNested, scan, serverRendered, timingFired } from "./boot.js";
import { encodeValue } from "./values.js";
import { CHILDREN_ATTR, MARKUP_ATTR } from "./render.js";
import { morph } from "./server.js";
import { currentAddress, pendingLink, subscribeAddress, subscribePendingLink } from "./navigator.js";
import { linkAttributes } from "./link.js";
import { embedParts, styleObject } from "./embed.js";
import { pictureParts } from "./picture.js";
import { currentLocale, currentLocales, subscribeLocale } from "./locale.js";
import { get, isPending, set, subscribe, whenSettled } from "./store.js";
const RenderedStoreContext = createContext(null);
const RENDERED_STORE_PROP = "$sv";
function slotOf(el) {
    return owned(el, "sf-s:not([data-sf-island]):not([data-sf-name])")[0] ?? null;
}
function namedSlotsOf(el) {
    return owned(el, "sf-s[data-sf-name]");
}
function adopted(slot, name) {
    return createElement(Adopted, {
        slot,
        name
    });
}
function Adopted({ slot, name }) {
    const node = useRef(null);
    const [html] = useState(()=>slot?.innerHTML ?? "");
    useLayoutEffect(()=>{
        if (node.current) adoptNodes(node.current, slot);
    }, []);
    const props = {
        ref: node,
        dangerouslySetInnerHTML: {
            __html: html
        },
        suppressHydrationWarning: true
    };
    if (name !== undefined) props["data-sf-name"] = name;
    if (slot?.hasAttribute(CHILDREN_ATTR)) props[CHILDREN_ATTR] = "";
    return createElement("sf-s", props);
}
function boxOf(pieces, html, from = null) {
    return {
        pieces,
        html,
        from,
        listeners: new Set()
    };
}
function refill(box, html) {
    if (box.html === html) return;
    box.html = html;
    box.pieces = piecesOf(html);
    for (const listener of Array.from(box.listeners))listener();
}
function PiecesRegion({ box, attrs }) {
    const subscribe = useCallback((listener)=>{
        box.listeners.add(listener);
        return ()=>box.listeners.delete(listener);
    }, [
        box
    ]);
    const pieces = useSyncExternalStore(subscribe, ()=>box.pieces, ()=>box.pieces);
    const region = useRef(null);
    const tree = pieces.some(holdsOwn);
    useEffect(()=>{
        if (tree && region.current) scan(region.current);
    });
    if (!tree) return createElement(Opaque, {
        key: "opaque",
        tag: "sf-s",
        attrs,
        html: box.html,
        from: box.from
    });
    return createElement("sf-s", {
        key: "tree",
        ...attrs,
        ref: region,
        suppressHydrationWarning: true
    }, ...nodesOf(pieces));
}
function Opaque({ tag, attrs, html, from }) {
    const [first] = useState(()=>unmarked(html));
    const shown = useRef(html);
    const node = useRef(null);
    useReleasing(node);
    useLayoutEffect(()=>{
        if (node.current) adoptNodes(node.current, from);
    }, []);
    useEffect(()=>{
        const el = node.current;
        if (!el) return;
        if (html !== shown.current) {
            const before = shown.current;
            shown.current = html;
            morph(el, html, before);
        }
        scan(el);
    }, [
        html
    ]);
    return createElement(tag, {
        ...attrs,
        ref: node,
        dangerouslySetInnerHTML: {
            __html: first
        },
        suppressHydrationWarning: true
    });
}
function holdsOwn(piece) {
    if (piece.kind === "island") return piece.entry?.mount === reactMounter;
    return piece.kind === "element" && piece.children.some(holdsOwn);
}
const PROP_NAMES = {
    class: "className",
    for: "htmlFor",
    tabindex: "tabIndex",
    readonly: "readOnly",
    maxlength: "maxLength",
    minlength: "minLength",
    colspan: "colSpan",
    rowspan: "rowSpan",
    autocomplete: "autoComplete",
    autofocus: "autoFocus",
    crossorigin: "crossOrigin",
    contenteditable: "contentEditable",
    enctype: "encType",
    formaction: "formAction",
    formnovalidate: "formNoValidate",
    novalidate: "noValidate",
    srcset: "srcSet",
    srcdoc: "srcDoc",
    "http-equiv": "httpEquiv",
    "accept-charset": "acceptCharset",
    itemprop: "itemProp",
    itemscope: "itemScope",
    itemtype: "itemType",
    usemap: "useMap",
    datetime: "dateTime",
    playsinline: "playsInline",
    referrerpolicy: "referrerPolicy",
    spellcheck: "spellCheck",
    inputmode: "inputMode",
    enterkeyhint: "enterKeyHint",
    fetchpriority: "fetchPriority",
    allowfullscreen: "allowFullScreen",
    autoplay: "autoPlay",
    nomodule: "noModule",
    popovertarget: "popoverTarget",
    popovertargetaction: "popoverTargetAction",
    "xlink:href": "xlinkHref",
    "xml:lang": "xmlLang"
};
const BOOLEAN_PROPS = new Set([
    "hidden",
    "disabled",
    "selected",
    "multiple",
    "readonly",
    "required",
    "open",
    "autofocus",
    "async",
    "defer",
    "novalidate",
    "formnovalidate",
    "allowfullscreen",
    "controls",
    "loop",
    "muted",
    "autoplay",
    "playsinline",
    "default",
    "reversed",
    "inert",
    "itemscope",
    "nomodule"
]);
const VOID_TAGS = new Set([
    "area",
    "base",
    "br",
    "col",
    "embed",
    "hr",
    "img",
    "input",
    "link",
    "meta",
    "source",
    "track",
    "wbr"
]);
function reactProps(tag, attrs, svg) {
    const props = {};
    for (const [name, value] of Object.entries(attrs)){
        if (name.startsWith("on")) continue;
        if (name === "style") props.style = styleOf(value);
        else if (name === "value" && (tag === "input" || tag === "select" || tag === "textarea")) props.defaultValue = value;
        else if (name === "checked") props.defaultChecked = true;
        else if (BOOLEAN_PROPS.has(name)) props[PROP_NAMES[name] ?? name] = true;
        else if (PROP_NAMES[name]) props[PROP_NAMES[name]] = value;
        else if (svg && name.includes("-") && !name.startsWith("data-") && !name.startsWith("aria-")) props[name.replace(/-([a-z])/g, (_, c)=>c.toUpperCase())] = value;
        else props[name] = value;
    }
    return props;
}
function styleOf(text) {
    const out = {};
    for (const part of text.split(";")){
        const at = part.indexOf(":");
        if (at < 0) continue;
        const name = part.slice(0, at).trim();
        out[name.startsWith("--") ? name : name.replace(/-([a-z])/g, (_, c)=>c.toUpperCase())] = part.slice(at + 1).trim();
    }
    return out;
}
function nodesOf(pieces, svg = false) {
    const out = [];
    pieces.forEach((piece, key)=>{
        if (piece.kind === "text") out.push(piece.text);
        else if (piece.kind === "island") out.push(piece.entry?.mount === reactMounter ? createElement(NestedIsland, {
            key: `${key}:${piece.moduleId}`,
            piece
        }) : createElement(Foreign, {
            key: `${key}:${piece.moduleId}`,
            piece
        }));
        else if (piece.kind === "element") {
            const inSvg = svg || piece.tag === "svg";
            const props = {
                ...reactProps(piece.tag, piece.attrs, inSvg),
                key
            };
            if (VOID_TAGS.has(piece.tag)) out.push(createElement(piece.tag, props));
            else if (piece.tag === "textarea") out.push(createElement("textarea", {
                ...props,
                defaultValue: piece.node.textContent ?? ""
            }));
            else if (piece.children.some(holdsOwn)) out.push(createElement(piece.tag, props, ...nodesOf(piece.children, inSvg)));
            else out.push(createElement(Opaque, {
                key,
                tag: piece.tag,
                attrs: props,
                html: piece.node.innerHTML,
                from: piece.node
            }));
        }
    });
    return out;
}
function markerAttrs(marker) {
    const attrs = {};
    for (const attr of Array.from(marker.attributes)){
        if (attr.name !== "data-sf-scheduled" && attr.name !== "data-sf-mounted") attrs[attr.name] = attr.value;
    }
    return attrs;
}
function propsScript(piece) {
    if (!piece.script) return null;
    return createElement("script", {
        type: "application/json",
        "data-sf-props": piece.marker.id,
        dangerouslySetInnerHTML: {
            __html: piece.script.textContent ?? ""
        },
        suppressHydrationWarning: true
    });
}
function useReleasing(node) {
    useEffect(()=>{
        const el = node.current;
        return ()=>{
            if (el) release(el);
        };
    }, []);
}
function Foreign({ piece }) {
    const node = useRef(null);
    const [html] = useState(()=>unmarked(piece.marker.innerHTML));
    useReleasing(node);
    useLayoutEffect(()=>{
        if (node.current) adoptNodes(node.current, piece.marker);
    }, []);
    const first = useRef(piece);
    useEffect(()=>{
        const el = node.current;
        if (!el || piece === first.current) return;
        first.current = piece;
        if (el.hasAttribute("data-sf-scheduled")) void patchIsland(el, piece.props, null, childrenRegion(piece.marker)?.innerHTML ?? null, piece.encoded);
    }, [
        piece
    ]);
    return createElement(Fragment, null, createElement("sf-i", {
        ...markerAttrs(piece.marker),
        ref: node,
        dangerouslySetInnerHTML: {
            __html: html
        },
        suppressHydrationWarning: true
    }), propsScript(piece));
}
function useTiming(when, find) {
    const [waiting] = useState(()=>{
        if (when === "load") return null;
        const made = timingFired(when, find);
        void made.then(()=>Object.assign(made, {
                status: "fulfilled",
                value: undefined
            }));
        return made;
    });
    return waiting;
}
function Timed({ waiting, children }) {
    if (waiting === null) return children;
    if (reactUse) reactUse(waiting);
    else if (waiting.status !== "fulfilled") throw waiting;
    return children;
}
const lazies = new WeakMap();
function componentFor(entry) {
    const ready = loadedModule(entry);
    if (ready !== undefined) return ready;
    let made = lazies.get(entry);
    if (!made) {
        made = lazy(()=>loadModule(entry).then((component)=>({
                    default: component
                })));
        lazies.set(entry, made);
    }
    return made;
}
function ClientOnly({ marker, at, ready, body }) {
    const [html] = useState(marker.innerHTML);
    const [mounted, setMounted] = useState(false);
    useLayoutEffect(()=>{
        if (at.current) adoptNodes(at.current, marker);
    }, []);
    useEffect(()=>{
        let live = true;
        void ready().then(()=>{
            if (live) setMounted(true);
        });
        return ()=>{
            live = false;
        };
    }, []);
    if (!mounted) return createElement("sf-i", {
        ...markerAttrs(marker),
        ref: at,
        dangerouslySetInnerHTML: {
            __html: html
        },
        suppressHydrationWarning: true
    });
    return createElement("sf-i", {
        ...markerAttrs(marker),
        ref: at
    }, body());
}
function NestedIsland({ piece }) {
    const node = useRef(null);
    const at = useCallback(()=>node.current, []);
    const box = useMemo(()=>{
        if (piece.children === null) return null;
        const region = childrenRegion(piece.marker);
        return boxOf(piece.children, region?.innerHTML ?? "", region);
    }, [
        piece
    ]);
    const entry = piece.entry;
    const [component] = useState(()=>componentFor(entry));
    const [id] = useState(piece.marker.id);
    const find = ()=>node.current ?? document.getElementById(id);
    const waiting = useTiming(piece.ssr ? piece.when : "load", find);
    useEffect(()=>{
        if (node.current) markRendered(node.current);
    });
    const childrenElement = box === null ? undefined : createElement(PiecesRegion, {
        box,
        attrs: {
            [CHILDREN_ATTR]: ""
        }
    });
    const render = ()=>islandElement(component, piece.props, piece.marker, false, null, {
            at,
            children: childrenElement
        });
    const body = ()=>createElement(Timed, {
            waiting
        }, render());
    const script = propsScript(piece);
    if (!piece.ssr) return createElement(Fragment, null, createElement(ClientOnly, {
        marker: piece.marker,
        at: node,
        ready: ()=>timingFired(piece.when, find).then(()=>loadModule(entry)),
        body: render
    }), script);
    const inner = nestedBehindBoundary(piece) ? createElement(Suspense, {
        fallback: null
    }, body()) : body();
    return createElement(Fragment, null, createElement("sf-i", {
        ...markerAttrs(piece.marker),
        ref: node,
        suppressHydrationWarning: true
    }, inner), script);
}
function nestedBehindBoundary(piece) {
    return piece.ssr && !(piece.when === "load" && loadedModule(piece.entry) !== undefined);
}
function placementTiming(marker, when) {
    return when ?? registeredIslands().get(marker.getAttribute("data-sf-module") ?? "")?.when ?? "load";
}
function placedBehindBoundary(region) {
    const marker = region.firstElementChild;
    if (marker?.tagName !== "SF-I" || !serverRendered(marker) || region.hasAttribute("data-sf-mode")) return false;
    if (registeredIslands().get(marker.getAttribute("data-sf-module") ?? "")?.mount !== reactMounter) return false;
    return placementTiming(marker, region.getAttribute("data-sf-when")) !== "load";
}
function bracketNested(el, children) {
    const bracket = (marker)=>{
        if (!marker.firstChild || marker.firstChild.nodeType === 8) return;
        marker.insertBefore(marker.ownerDocument.createComment("$"), marker.firstChild);
        marker.appendChild(marker.ownerDocument.createComment("/$"));
    };
    const walk = (pieces)=>{
        for (const piece of pieces){
            if (piece.kind === "element") walk(piece.children);
            if (piece.kind !== "island" || piece.entry?.mount !== reactMounter) continue;
            if (nestedBehindBoundary(piece)) bracket(piece.marker);
            if (piece.children) walk(piece.children);
        }
    };
    if (children) walk(children);
    for (const region of regionsOf(el).slots){
        if (placedBehindBoundary(region)) bracket(region.firstElementChild);
    }
}
const childrenBoxes = new WeakMap();
const children = new WeakMap();
function childrenFor(el) {
    const made = children.get(el);
    if (made) return made;
    const box = childrenBoxes.get(el);
    const slot = box ? null : slotOf(el);
    if (!box && (!slot || slot.hasAttribute(CHILDREN_ATTR))) return undefined;
    const element = box ? createElement(PiecesRegion, {
        box,
        attrs: {
            [CHILDREN_ATTR]: ""
        }
    }) : adopted(slot);
    children.set(el, element);
    return element;
}
function patchChildren(el, fresh) {
    const box = childrenBoxes.get(el);
    if (fresh !== null && box) refill(box, fresh);
}
const MARKUP_PROP = "$sfm";
const markupBoxes = new WeakMap();
const markupElements = new WeakMap();
function ownOf(el, selector) {
    return owned(el, selector)[0] ?? null;
}
function markupFor(el, n) {
    let elements = markupElements.get(el);
    if (!elements) markupElements.set(el, elements = new Map());
    const made = elements.get(n);
    if (made) return made;
    let boxes = markupBoxes.get(el);
    if (!boxes) markupBoxes.set(el, boxes = new Map());
    let box = boxes.get(n);
    if (!box) {
        const placed = ownOf(el, `sf-s[${MARKUP_ATTR}="${n}"]`);
        const held = ownOf(el, `template[${MARKUP_ATTR}="${n}"]`);
        box = placed ? boxOf(readPieces(placed.childNodes), placed.innerHTML, placed) : held ? boxOf(readPieces(held.content.childNodes), held.innerHTML, held) : boxOf([], "");
        held?.remove();
        boxes.set(n, box);
    }
    const element = createElement(PiecesRegion, {
        key: `m${n}`,
        box,
        attrs: {
            [MARKUP_ATTR]: String(n)
        }
    });
    elements.set(n, element);
    return element;
}
function patchMarkup(el, fresh) {
    if (fresh === null) return;
    let boxes = markupBoxes.get(el);
    if (!boxes) markupBoxes.set(el, boxes = new Map());
    for (const [key, markup] of Object.entries(fresh)){
        const n = Number(key);
        const box = boxes.get(n);
        if (box) refill(box, markup);
        else boxes.set(n, boxOf(piecesOf(markup), markup));
    }
}
function isMarker(value) {
    return typeof value === "object" && value !== null && !Array.isArray(value) && Object.keys(value).length === 1 && typeof value[MARKUP_PROP] === "number";
}
function holdsMarker(value) {
    if (isMarker(value)) return true;
    if (Array.isArray(value)) return value.some(holdsMarker);
    if (typeof value === "object" && value !== null && !isElement(value)) return Object.values(value).some(holdsMarker);
    return false;
}
function withMarkup(value, el) {
    if (isMarker(value)) return markupFor(el, value[MARKUP_PROP]);
    if (!holdsMarker(value)) return value;
    if (Array.isArray(value)) return value.map((item)=>withMarkup(item, el));
    return Object.fromEntries(Object.entries(value).map(([k, v])=>[
            k,
            withMarkup(v, el)
        ]));
}
const slotProps = new WeakMap();
function slotPropsFor(el) {
    const held = slotProps.get(el);
    if (held) return held;
    const props = {};
    for (const slot of namedSlotsOf(el)){
        const name = slot.getAttribute("data-sf-name") ?? "";
        props[name] = adopted(slot, name);
    }
    slotProps.set(el, props);
    return props;
}
const RegionsContext = createContext(null);
const regions = new WeakMap();
function regionsOf(el) {
    const held = regions.get(el);
    if (held) return held;
    const slots = owned(el, "sf-s[data-sf-island]");
    const byKey = new Map();
    for (const slot of slots){
        const key = slot.getAttribute("data-sf-region");
        if (key) byKey.set(key, slot);
    }
    const built = {
        root: el,
        byKey,
        slots,
        next: 0,
        sources: null,
        gen: 0
    };
    regions.set(el, built);
    return built;
}
const KEY_PROP = "__sfKey";
const REGION_KEY = "$k";
function keyOf(children) {
    if (!isValidElement(children)) return null;
    const key = children.props[KEY_PROP];
    return typeof key === "string" ? key : null;
}
function propsOf(children) {
    if (!isValidElement(children)) return {};
    const { [KEY_PROP]: _key, ...rest } = children.props;
    return rest;
}
function rootIn(region) {
    const first = region.firstElementChild;
    return first?.tagName === "SF-I" && first.hasAttribute("data-sf-scheduled") ? first : null;
}
export function Island({ when, mode, children }) {
    const regions = useContext(RegionsContext);
    const key = keyOf(children);
    const node = useRef(null);
    const consumed = useRef(-1);
    const hoisted = useRef(undefined);
    const [claimed] = useState(()=>{
        if (!regions) return {
            html: "",
            inline: false
        };
        const held = key === null ? regions.slots[regions.next++] : regions.byKey.get(key);
        if (held) {
            if (key !== null) regions.byKey.delete(key);
            return {
                html: held.innerHTML,
                inline: false,
                held
            };
        }
        return {
            html: "",
            inline: key === null || !regions.sources?.has(key)
        };
    });
    const marker = claimed.held?.firstElementChild;
    const inTree = mode !== "server" && marker?.tagName === "SF-I" && registeredIslands().get(marker.getAttribute("data-sf-module") ?? "")?.mount === reactMounter;
    useLayoutEffect(()=>{
        if (node.current && !inTree) adoptNodes(node.current, claimed.held ?? null);
    }, []);
    useEffect(()=>{
        const region = node.current;
        if (!region || !regions || claimed.inline || inTree) return;
        const fresh = regions.gen !== consumed.current;
        consumed.current = regions.gen;
        const source = fresh && key !== null ? regions.sources?.get(key) ?? null : null;
        const mounted = rootIn(region);
        if (!mounted) {
            if (source) region.innerHTML = source.html;
            if (region.firstElementChild) scan(region);
            return;
        }
        if (source) {
            hoisted.current = source.props[HOISTED_PROP];
            void patchIsland(mounted, source.props, source.nested, source.children, source.encoded);
            return;
        }
        if (hoisted.current === undefined) hoisted.current = islandState(mounted)?.props[HOISTED_PROP];
        const next = propsOf(children);
        if (hoisted.current !== undefined) next[HOISTED_PROP] = hoisted.current;
        void patchIsland(mounted, next, null);
    });
    const child = isValidElement(children) ? cloneElement(children, {
        [KEY_PROP]: undefined
    }) : children;
    if (claimed.inline) return createElement(Fragment, null, child);
    const props = {
        ref: node,
        "data-sf-island": ""
    };
    if (key !== null) props["data-sf-region"] = key;
    if (when) props["data-sf-when"] = when;
    if (mode === "server") props["data-sf-mode"] = mode;
    if (inTree && marker) {
        const source = key !== null ? regions?.sources?.get(key) : undefined;
        return createElement("sf-s", {
            ...props,
            suppressHydrationWarning: true
        }, createElement(PlacedIsland, {
            marker,
            when,
            source,
            child
        }));
    }
    return createElement("sf-s", {
        ...props,
        dangerouslySetInnerHTML: {
            __html: claimed.html
        },
        suppressHydrationWarning: true
    });
}
function PlacedIsland({ marker, when, source, child }) {
    const node = useRef(null);
    const at = useCallback(()=>node.current, []);
    const [written] = useState(()=>markerProps(marker));
    const [script] = useState(()=>written.script?.textContent ?? null);
    useEffect(()=>{
        if (node.current) markRendered(node.current);
    });
    const timing = placementTiming(marker, when);
    const find = ()=>node.current ?? marker;
    const waiting = useTiming(serverRendered(marker) ? timing : "load", find);
    const props = source?.props ?? written.props;
    const render = ()=>islandScope(createElement(Fragment, null, child), props, marker, false, null, at);
    const body = ()=>createElement(Timed, {
            waiting
        }, render());
    const scriptElement = script === null ? null : createElement("script", {
        type: "application/json",
        "data-sf-props": marker.id,
        dangerouslySetInnerHTML: {
            __html: script
        },
        suppressHydrationWarning: true
    });
    if (!serverRendered(marker)) return createElement(Fragment, null, createElement(ClientOnly, {
        marker,
        at: node,
        ready: ()=>timingFired(timing, find),
        body: render
    }), scriptElement);
    const inner = timing === "load" ? body() : createElement(Suspense, {
        fallback: null
    }, body());
    return createElement(Fragment, null, createElement("sf-i", {
        ...markerAttrs(marker),
        ref: node,
        suppressHydrationWarning: true
    }, inner), scriptElement);
}
let placed = 0;
export function Mount({ module, props = {}, when }) {
    const region = useRef(null);
    const [id] = useState(()=>`sf-m${++placed}`);
    useEffect(()=>{
        const host = region.current;
        if (!host) return;
        const mounted = host.querySelector("sf-i");
        if (mounted) {
            void patchIsland(mounted, props);
            return;
        }
        const marker = document.createElement("sf-i");
        marker.id = id;
        marker.setAttribute("data-sf-module", module);
        const script = document.createElement("script");
        script.type = "application/json";
        script.setAttribute("data-sf-props", id);
        script.textContent = JSON.stringify(encodeValue(props));
        host.append(marker, script);
        scan(host);
    });
    const attrs = {
        ref: region,
        "data-sf-island": "",
        suppressHydrationWarning: true
    };
    if (when) attrs["data-sf-when"] = when;
    return createElement("sf-s", attrs);
}
export const FOREIGN = Symbol.for("sf.foreign");
export function foreign(module) {
    const Foreign = (props)=>{
        if (props.children !== undefined) throw new Error(`${module} is mounted by another framework, so it takes no React children`);
        return createElement(Mount, {
            module,
            props
        });
    };
    return Object.assign(Foreign, {
        [FOREIGN]: module
    });
}
export function island(component, options = {}) {
    return function IslandOf(props) {
        return createElement(Island, {
            when: options.when,
            mode: options.mode
        }, createElement(component, props));
    };
}
export function Slot({ name }) {
    const regions = useContext(RegionsContext);
    const [slot] = useState(()=>regions ? namedSlotsOf(regions.root).find((s)=>s.getAttribute("data-sf-name") === name) ?? null : null);
    const [html] = useState(()=>slot?.innerHTML ?? "");
    const node = useRef(null);
    useLayoutEffect(()=>{
        if (node.current) adoptNodes(node.current, slot);
    }, []);
    return createElement("sf-s", {
        ref: node,
        "data-sf-name": name,
        dangerouslySetInnerHTML: {
            __html: html
        },
        suppressHydrationWarning: true
    });
}
export function settled(value) {
    if (value === null || typeof value !== "object" && typeof value !== "function" || typeof value.then !== "function") {
        return value;
    }
    const react = ReactModule;
    if (react.use !== undefined) {
        return react.use(value);
    }
    const tracked = value;
    if (tracked.status === "fulfilled") {
        return tracked.value;
    }
    if (tracked.status === "rejected") {
        throw tracked.reason;
    }
    if (tracked.status === undefined) {
        tracked.status = "pending";
        tracked.then((held)=>{
            tracked.status = "fulfilled";
            tracked.value = held;
        }, (why)=>{
            tracked.status = "rejected";
            tracked.reason = why;
        });
    }
    throw tracked;
}
export function Await({ resolve, children }) {
    const value = settled(resolve);
    return createElement(Fragment, null, typeof children === "function" ? children(value) : children);
}
export function useStore(k, initial) {
    const [fallback] = useState(initial);
    const rendered = useContext(RenderedStoreContext);
    const committed = useRef(false);
    useEffect(()=>{
        committed.current = true;
    }, []);
    const read = ()=>{
        const held = get(k);
        return held === undefined ? fallback : held;
    };
    const renderedRead = ()=>rendered !== null && k in rendered ? rendered[k] : fallback;
    const value = useSyncExternalStore((changed)=>subscribe(k, changed), read, renderedRead);
    const setter = useCallback((next)=>set(k, next), [
        k
    ]);
    if (rendered === null && !committed.current) suspendOn(k);
    return [
        value,
        setter
    ];
}
const reactUse = ReactModule.use;
const seeds = new Map();
function suspendOn(k) {
    let seed = seeds.get(k);
    if (isPending(k) && (seed === undefined || seed.status === "fulfilled")) {
        const waiting = whenSettled([
            k
        ]);
        void waiting.then(()=>Object.assign(waiting, {
                status: "fulfilled",
                value: undefined
            }));
        seeds.set(k, waiting);
        seed = waiting;
    }
    if (reactUse) {
        if (seed !== undefined) reactUse(seed);
        return;
    }
    if (isPending(k) && seed !== undefined) throw seed;
}
export function useLocale() {
    return useSyncExternalStore(subscribeLocale, currentLocale, currentLocale);
}
export function useLocales() {
    return useSyncExternalStore(subscribeLocale, currentLocales, currentLocales);
}
const addressPath = ()=>currentAddress().path;
const addressQuery = ()=>currentAddress().query;
const addressParams = ()=>currentAddress().params;
export function usePath() {
    return useSyncExternalStore(subscribeAddress, addressPath, addressPath);
}
export function useQuery() {
    return useSyncExternalStore(subscribeAddress, addressQuery, addressQuery);
}
export function useParams() {
    return useSyncExternalStore(subscribeAddress, addressParams, addressParams);
}
const LinkContext = createContext(null);
const IslandContext = createContext(null);
export function Link(props) {
    const anchor = useRef(null);
    return createElement(LinkContext.Provider, {
        value: anchor
    }, createElement("a", {
        ...linkAttributes(props),
        ref: anchor
    }));
}
export function useLinkStatus() {
    const link = useContext(LinkContext);
    const island = useContext(IslandContext);
    const pending = useSyncExternalStore(subscribePendingLink, ()=>{
        const at = pendingLink();
        return at !== null && at === (link ? link.current : island?.()?.closest("a") ?? null);
    }, ()=>false);
    return {
        pending
    };
}
const FETCH_PRIORITY = Number(version.split(".")[0]) >= 19 ? "fetchPriority" : "fetchpriority";
export function Picture(props) {
    const parts = pictureParts(props, FETCH_PRIORITY);
    if (parts === null) return null;
    const { img, sources } = parts;
    if (sources === null) return createElement("img", img);
    return createElement("picture", null, ...sources.map((source)=>createElement("source", source)), createElement("img", img));
}
export function Place({ name, as = "div", ...attrs }) {
    return createElement(as, {
        ...attrs,
        id: name,
        dangerouslySetInnerHTML: EMPTY_HTML,
        suppressHydrationWarning: true
    });
}
const EMPTY_HTML = {
    __html: ""
};
export function Embed(props) {
    const parts = embedParts(props);
    const react = (attrs)=>{
        const { style, class: className, ...rest } = attrs;
        return {
            ...rest,
            ...className ? {
                className
            } : {},
            ...style ? {
                style: styleObject(style)
            } : {}
        };
    };
    const face = [
        ...parts.still ? [
            createElement("img", {
                key: "still",
                ...react(parts.still)
            })
        ] : [],
        createElement("span", {
            key: "title",
            ...react(parts.title)
        }, props.title),
        createElement("span", {
            key: "play",
            ...react(parts.play)
        }, "\u25B6")
    ];
    return createElement("div", react(parts.outer), createElement("button", react(parts.button), ...face));
}
const HoistContext = createContext(null);
const HOISTED_PROP = "$h";
const PathContext = createContext([]);
export function useBrowser() {
    const [mounted, setMounted] = useState(false);
    useEffect(()=>{
        setMounted(true);
    }, []);
    return useCallback((compute)=>mounted ? compute() : null, [
        mounted
    ]);
}
export function useHoisted(module) {
    const table = useContext(HoistContext);
    const base = useContext(PathContext);
    return useMemo(()=>{
        const path = [
            ...base
        ];
        const key = (id)=>path.length === 0 ? `${module}|${id}` : `${module}|${id}@${path.join(".")}`;
        return {
            r (id, compute) {
                if (table === null) return compute();
                const k = key(id);
                return k in table ? table[k] : compute();
            },
            c (id, hit, miss) {
                const k = key(id);
                const html = table === null ? undefined : table[k];
                if (typeof html === "string") return hit({
                    __html: html
                });
                if (miss !== undefined) return miss();
                throw new Error(table === null ? `${k} is a subtree the server renders, but this root mounted with no hoisted table: render it through the server or register it as an island` : `${k} is a subtree the server renders and the table it mounted with holds no markup for it`);
            },
            k (id) {
                return key(`i${id}`);
            },
            p (id, element) {
                return underPath(element, [
                    ...path,
                    `c${id}`
                ]);
            },
            e (index) {
                path.push(index);
            },
            x () {
                path.pop();
            },
            w (value) {
                return isElement(value) ? underPath(value, [
                    ...path
                ]) : value;
            },
            id (id) {
                return `_S_${key(id)}_`;
            },
            l (f) {
                return (...args)=>{
                    path.push(typeof args[1] === "number" ? args[1] : -1);
                    try {
                        const out = f(...args);
                        if (isElement(out)) {
                            return underPath(out, [
                                ...path
                            ]);
                        }
                        return out;
                    } finally{
                        path.pop();
                    }
                };
            }
        };
    }, [
        table,
        module,
        base
    ]);
}
function underPath(element, path) {
    return createElement(PathContext.Provider, element.key === null ? {
        value: path
    } : {
        key: element.key,
        value: path
    }, element);
}
function isElement(value) {
    return typeof value === "object" && value !== null && "$$typeof" in value && "key" in value;
}
export function withHoisted(table, element) {
    return createElement(HoistContext.Provider, {
        value: table
    }, element);
}
function splitHoisted(props) {
    const { [HOISTED_PROP]: hoisted, [REGION_KEY]: _key, [RENDERED_STORE_PROP]: rendered, ...rest } = props;
    return [
        rest,
        hoisted ?? null,
        rendered ?? null
    ];
}
function withRegions(el, element, patched, sources) {
    const state = regionsOf(el);
    if (patched) {
        state.sources = sources === undefined ? islandState(el)?.regions ?? null : sources;
        state.gen += 1;
    }
    return createElement(RegionsContext.Provider, {
        value: state
    }, element);
}
function islandElement(component, props, el, patched, sources, scope = {
    at: ()=>el,
    children: childrenFor(el)
}) {
    const [own] = splitHoisted(props);
    const element = createElement(component, {
        ...withMarkup(own, el),
        ...slotPropsFor(el)
    }, scope.children);
    return islandScope(element, props, el, patched, sources, scope.at);
}
function islandScope(element, props, el, patched, sources, at) {
    const [, hoisted, rendered] = splitHoisted(props);
    const under = createElement(RenderedStoreContext.Provider, {
        value: rendered
    }, withHoisted(hoisted, element));
    return createElement(IslandContext.Provider, {
        value: at
    }, createElement(Mounting, {
        at
    }, withRegions(el, under, patched, sources)));
}
function Mounting({ at, children }) {
    useEffect(()=>{
        const el = at();
        if (el) scan(el);
    });
    return createElement(Fragment, null, children);
}
const suspending = new WeakSet();
function rootElement(element, el) {
    return suspending.has(el) ? createElement(Suspense, {
        fallback: null
    }, element) : element;
}
const held = new WeakMap();
const heldByRoot = new WeakMap();
function HydratedRoot({ box, initial }) {
    const subscribe = useCallback((listener)=>{
        box.listeners.add(listener);
        return ()=>box.listeners.delete(listener);
    }, [
        box
    ]);
    useEffect(()=>box.commit(), [
        box
    ]);
    return useSyncExternalStore(subscribe, ()=>box.element, ()=>initial);
}
const Activity = ReactModule.Activity;
const inner = new WeakMap();
const hidden = new WeakSet();
const showing = new Map();
const SHOWN_LIMIT_MS = 1000;
function Shown({ el }) {
    useLayoutEffect(()=>{
        showing.get(el)?.();
    }, [
        el
    ]);
    return null;
}
function underActivity(el, element) {
    inner.set(el, element);
    return Activity ? createElement(Activity, {
        mode: hidden.has(el) ? "hidden" : "visible"
    }, createElement(Fragment, null, element, createElement(Shown, {
        el
    }))) : element;
}
function markActivity(el) {
    if (!Activity) return;
    el.insertBefore(el.ownerDocument.createComment("&"), el.firstChild);
    el.appendChild(el.ownerDocument.createComment("/&"));
}
export const reactMounter = (component, props, el, hydrate, pieces)=>{
    const region = childrenRegion(el);
    if (pieces !== null) childrenBoxes.set(el, boxOf(pieces, region?.innerHTML ?? "", region));
    if (region instanceof HTMLTemplateElement) region.remove();
    if (hydrate) bracketNested(el, pieces);
    const element = islandElement(component, props, el, false);
    hidden.delete(el);
    if (hydrate) {
        let commit = ()=>{};
        const committed = new Promise((resolve)=>commit = resolve);
        const box = {
            element,
            listeners: new Set(),
            done: false,
            committed,
            commit: ()=>{}
        };
        box.commit = ()=>{
            box.done = true;
            commit();
        };
        held.set(el, box);
        markActivity(el);
        let mismatched = false;
        const onRecoverableError = (error)=>{
            if (!mismatched) hydrationMismatch(el, error);
            mismatched = true;
        };
        const root = hydrateRoot(el, underActivity(el, createElement(HydratedRoot, {
            box,
            initial: element
        })), {
            onRecoverableError
        });
        heldByRoot.set(root, box);
        return root;
    }
    held.delete(el);
    suspending.add(el);
    const root = createRoot(el);
    root.render(underActivity(el, rootElement(element, el)));
    return root;
};
export const reactPatcher = (handle, component, props, el)=>{
    patchChildren(el, islandState(el)?.children ?? null);
    patchMarkup(el, islandState(el)?.markup ?? null);
    const element = rootElement(islandElement(component, props, el, true), el);
    const box = held.get(el);
    if (box === undefined) {
        handle.render(underActivity(el, element));
        return;
    }
    box.element = element;
    for (const listener of Array.from(box.listeners))listener();
};
export const reactPauser = (handle, el, paused)=>{
    const element = inner.get(el);
    const box = held.get(el);
    if (!Activity || element === undefined || box !== undefined && !box.done) return false;
    if (paused) {
        hidden.add(el);
        handle.render(underActivity(el, element));
        return true;
    }
    hidden.delete(el);
    const shown = new Promise((resolve)=>{
        const done = ()=>{
            showing.delete(el);
            resolve();
        };
        showing.set(el, done);
        setTimeout(done, SHOWN_LIMIT_MS);
    });
    handle.render(underActivity(el, element));
    return shown;
};
export const reactUnmounter = (handle)=>{
    const root = handle;
    const box = heldByRoot.get(root);
    if (box === undefined || box.done) {
        root.unmount();
        return;
    }
    void box.committed.then(()=>root.unmount());
};
rendersNested(reactMounter);
export { createContext, useContext as use };
//# sourceMappingURL=react.js.map
