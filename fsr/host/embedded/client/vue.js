import { createApp, createCommentVNode, createSSRApp, createTextVNode, defineAsyncComponent, defineComponent, getCurrentInstance, h, hydrateOnIdle, hydrateOnVisible, inject, onBeforeUnmount, onMounted, onScopeDispose, onUpdated, provide, reactive, ref, shallowRef, watch } from "vue";
import { adoptNodes, childrenRegion, hydrationMismatch, islandState, loadedModule, loadModule, markRendered, patchIsland, piecesOf, release, rendersNested, scan, timingFired, unmarked } from "./boot.js";
import { CHILDREN_ATTR, PLACED_ISLAND, PLACED_OPEN, REGION_KEY } from "./render.js";
import { morph } from "./server.js";
import { encodeValue } from "./values.js";
import { get, set, subscribe } from "./store.js";
import { currentLocale, subscribeLocale } from "./locale.js";
import { linkAttributes } from "./link.js";
import { currentAddress, pendingLink, subscribeAddress, subscribePendingLink } from "./navigator.js";
import { pictureParts } from "./picture.js";
import { embedParts } from "./embed.js";
const held = new WeakMap();
const RUNTIME_PROPS = [
    "$h",
    "$k",
    "$s",
    "$sv"
];
const RENDERED_STORE = Symbol("sf-rendered-store");
const ISLAND = Symbol("sf-island");
const LINK = Symbol("sf-link");
function ownProps(props) {
    const own = {};
    for (const key of Object.keys(props)){
        if (!RUNTIME_PROPS.includes(key)) own[key] = props[key];
    }
    return own;
}
const childrenHeld = new WeakMap();
function holdsOwn(piece) {
    if (piece.kind === "island") return piece.entry?.mount === vueMounter;
    return piece.kind === "element" && piece.children.some(holdsOwn);
}
function regionNode(attrs, held) {
    const { pieces, html, from } = held;
    if (!pieces.some(holdsOwn)) return h(Opaque, {
        tag: "sf-s",
        attrs,
        html,
        from
    });
    return h(Scanned, {
        tag: "sf-s",
        attrs
    }, ()=>vnodesOf(pieces));
}
const Scanned = defineComponent({
    name: "SfScanned",
    props: {
        tag: {
            type: String,
            required: true
        },
        attrs: {
            type: Object,
            required: true
        }
    },
    setup (props, { slots }) {
        const node = shallowRef(null);
        const rescan = ()=>{
            if (node.value) scan(node.value);
        };
        onMounted(rescan);
        onUpdated(rescan);
        return ()=>h(props.tag, {
                ...props.attrs,
                ref: node
            }, slots.default?.());
    }
});
const Opaque = defineComponent({
    name: "SfOpaque",
    props: {
        tag: {
            type: String,
            required: true
        },
        attrs: {
            type: Object,
            required: true
        },
        html: {
            type: String,
            required: true
        },
        from: {
            type: Object,
            default: null
        }
    },
    setup (props) {
        const node = shallowRef(null);
        const first = unmarked(props.html);
        let shown = props.html;
        onMounted(()=>{
            if (!node.value) return;
            adoptNodes(node.value, props.from);
            scan(node.value);
        });
        watch(()=>props.html, (html)=>{
            const el = node.value;
            if (!el || html === shown) return;
            const before = shown;
            shown = html;
            morph(el, html, before);
            scan(el);
        }, {
            flush: "post"
        });
        onBeforeUnmount(()=>{
            if (node.value) release(node.value);
        });
        return ()=>h(props.tag, {
                ...props.attrs,
                ref: node,
                innerHTML: first
            });
    }
});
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
function vnodesOf(pieces) {
    const out = [];
    pieces.forEach((piece, key)=>{
        if (piece.kind === "text") out.push(createTextVNode(piece.text));
        else if (piece.kind === "comment") out.push(createCommentVNode(piece.text));
        else if (piece.kind === "island") {
            out.push(h(piece.entry?.mount === vueMounter ? NestedIsland : Foreign, {
                key: `${key}:${piece.moduleId}`,
                piece
            }));
            const script = propsScript(piece);
            if (script) out.push(script);
        } else if (VOID_TAGS.has(piece.tag)) out.push(h(piece.tag, {
            ...piece.attrs,
            key
        }));
        else if (piece.children.some(holdsOwn)) out.push(h(piece.tag, {
            ...piece.attrs,
            key
        }, vnodesOf(piece.children)));
        else out.push(h(Opaque, {
            key,
            tag: piece.tag,
            attrs: piece.attrs,
            html: piece.node.innerHTML,
            from: piece.node
        }));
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
    return h("script", {
        type: "application/json",
        "data-sf-props": piece.marker.id,
        innerHTML: piece.script.textContent ?? ""
    });
}
const Foreign = defineComponent({
    name: "SfForeign",
    props: {
        piece: {
            type: Object,
            required: true
        }
    },
    setup (props) {
        const node = shallowRef(null);
        const html = unmarked(props.piece.marker.innerHTML);
        onMounted(()=>{
            if (node.value) adoptNodes(node.value, props.piece.marker);
        });
        watch(()=>props.piece, (piece)=>{
            const el = node.value;
            if (el?.hasAttribute("data-sf-scheduled")) void patchIsland(el, piece.props, null, childrenRegion(piece.marker)?.innerHTML ?? null, piece.encoded);
        });
        onBeforeUnmount(()=>{
            if (node.value) release(node.value);
        });
        return ()=>h("sf-i", {
                ...markerAttrs(props.piece.marker),
                ref: node,
                innerHTML: html
            });
    }
});
const IslandScope = defineComponent({
    name: "SfIslandScope",
    props: {
        at: {
            type: Function,
            required: true
        },
        values: {
            type: Object,
            required: true
        }
    },
    setup (props, { slots }) {
        provide(ISLAND, props.at);
        const outer = inject(RENDERED_STORE, null);
        provide(RENDERED_STORE, {
            values: props.values,
            get hydrating () {
                return outer?.hydrating ?? false;
            }
        });
        return ()=>slots.default?.()[0];
    }
});
const NestedIsland = defineComponent({
    name: "SfNestedIsland",
    props: {
        piece: {
            type: Object,
            required: true
        }
    },
    setup (props) {
        const node = shallowRef(null);
        const id = props.piece.marker.id;
        const find = ()=>node.value ?? document.getElementById(id);
        const entry = props.piece.entry;
        const when = props.piece.when;
        const ready = loadedModule(entry);
        const component = when === "load" && ready !== undefined ? componentOf(ready) : defineAsyncComponent({
            loader: ()=>timingFired(when, find).then(()=>loadModule(entry)).then(componentOf),
            hydrate: when === "visible" ? hydrateOnVisible() : when === "idle" ? hydrateOnIdle() : undefined,
            suspensible: false
        });
        const rendered = inject(RENDERED_STORE, null);
        const hydrating = rendered !== null && (rendered.hydrating || getCurrentInstance()?.vnode.el != null);
        const live = ref(props.piece.ssr || !hydrating);
        const html = props.piece.marker.innerHTML;
        onMounted(()=>{
            if (node.value) markRendered(node.value);
            live.value = true;
        });
        onUpdated(()=>{
            if (node.value) markRendered(node.value);
        });
        return ()=>{
            const piece = props.piece;
            const attrs = {
                ...markerAttrs(piece.marker),
                ref: node
            };
            if (!live.value) return h("sf-i", {
                ...attrs,
                innerHTML: html
            });
            const values = piece.props.$sv ?? {};
            const region = childrenRegion(piece.marker);
            const slots = piece.children === null ? undefined : {
                default: ()=>regionNode({
                        [CHILDREN_ATTR]: ""
                    }, {
                        pieces: piece.children ?? [],
                        html: region?.innerHTML ?? "",
                        from: region
                    })
            };
            const body = h(IslandScope, {
                at: find,
                values
            }, ()=>h(component, ownProps(piece.props), slots));
            return h("sf-i", attrs, [
                body
            ]);
        };
    }
});
function rootFor(component, props, el, pieces) {
    const state = reactive(ownProps(props));
    const region = childrenRegion(el);
    const children = shallowRef(pieces === null ? null : {
        pieces,
        html: region?.innerHTML ?? "",
        from: region
    });
    if (region?.tagName === "TEMPLATE") region.remove();
    const root = defineComponent({
        name: "SfIsland",
        setup () {
            return ()=>{
                const held = children.value;
                return h(component, state, held === null ? undefined : {
                    default: ()=>regionNode({
                            [CHILDREN_ATTR]: ""
                        }, held)
                });
            };
        }
    });
    return {
        root,
        props: state,
        children
    };
}
function componentOf(module) {
    const holder = module;
    return holder && holder.default || module;
}
function startTeleports(el, props) {
    const name = typeof props[REGION_KEY] === "string" ? props[REGION_KEY] : el.id;
    const set = new Set();
    for (const open of Array.from(document.querySelectorAll(`template[${PLACED_OPEN}]`))){
        const target = open.parentNode;
        if (!target || set.has(target) || open.getAttribute(PLACED_ISLAND) !== name) continue;
        target._lpa = open.nextSibling;
        set.add(target);
    }
    if (!set.has(document.body)) document.body._lpa = null;
}
export const vueMounter = (module, props, el, hydrate, pieces)=>{
    const { root, props: state, children } = rootFor(componentOf(module), props, el, pieces);
    const app = hydrate ? createSSRApp(root) : createApp(root);
    if (hydrate) {
        app.config.warnHandler = (message, _instance, trace)=>{
            if (/^Hydration .*mismatch/.test(message)) hydrationMismatch(el, message);
            else console.warn(`[Vue warn]: ${message}${trace ? `\n${trace}` : ""}`);
        };
    }
    const rendered = {
        values: props.$sv ?? {},
        hydrating: hydrate
    };
    app.provide(RENDERED_STORE, rendered);
    app.provide(ISLAND, ()=>el);
    held.set(el, state);
    childrenHeld.set(el, children);
    if (hydrate) startTeleports(el, props);
    app.mount(el);
    rendered.hydrating = false;
    return app;
};
export const vueUnmounter = (handle, el)=>{
    handle.unmount();
    held.delete(el);
    childrenHeld.delete(el);
};
export const vuePatcher = (handle, module, props, el)=>{
    const state = held.get(el);
    if (!state) return;
    const next = ownProps(props);
    for (const key of Object.keys(state)){
        if (!(key in next)) delete state[key];
    }
    Object.assign(state, next);
    const fresh = islandState(el)?.children ?? null;
    const children = childrenHeld.get(el);
    if (fresh !== null && children?.value && children.value.html !== fresh) children.value = {
        pieces: piecesOf(fresh),
        html: fresh,
        from: null
    };
};
rendersNested(vueMounter);
export function useStore(key, initial) {
    const rendered = inject(RENDERED_STORE, null);
    const hydrating = rendered !== null && (rendered.hydrating || getCurrentInstance()?.vnode.el != null);
    const values = hydrating ? rendered.values : null;
    const live = ()=>get(key) ?? initial;
    const state = reactive({
        value: values === null ? live() : key in values ? values[key] : initial
    });
    let ours = false;
    const off = subscribe(key, (next)=>{
        if (ours) return;
        state.value = next;
    });
    onScopeDispose(off);
    if (values !== null) {
        onMounted(()=>{
            const now = live();
            if (!Object.is(state.value, now)) state.value = now;
        });
    }
    return new Proxy(state, {
        get: (target, name)=>target[name],
        set: (target, name, value)=>{
            target[name] = value;
            if (name === "value") {
                ours = true;
                set(key, value);
                ours = false;
            }
            return true;
        }
    });
}
function addressRef(read) {
    const held = shallowRef(read());
    onScopeDispose(subscribeAddress(()=>{
        held.value = read();
    }));
    return held;
}
export function usePath() {
    return addressRef(()=>currentAddress().path);
}
export function useQuery() {
    return addressRef(()=>currentAddress().query);
}
export function useParams() {
    return addressRef(()=>currentAddress().params);
}
export function useLocale() {
    const locale = ref(currentLocale());
    onScopeDispose(subscribeLocale((next)=>{
        locale.value = next;
    }));
    return locale;
}
export function useLinkStatus() {
    const link = inject(LINK, null);
    const island = inject(ISLAND, null);
    const status = reactive({
        pending: false
    });
    const update = ()=>{
        const at = pendingLink();
        status.pending = at !== null && at === (link ? link.value : island?.()?.closest("a") ?? null);
    };
    update();
    onScopeDispose(subscribePendingLink(update));
    return status;
}
let placed = 0;
export const Place = defineComponent({
    name: "SfPlace",
    props: {
        name: {
            type: String,
            required: true
        },
        as: {
            type: String,
            default: "div"
        }
    },
    setup (props) {
        return ()=>h(props.as, {
                id: props.name
            });
    }
});
export const Mount = defineComponent({
    name: "SfMount",
    props: {
        module: {
            type: String,
            required: true
        },
        props: {
            type: Object,
            default: ()=>({})
        },
        when: {
            type: String,
            default: undefined
        }
    },
    setup (props) {
        const region = ref(null);
        const id = `sf-m${++placed}`;
        const apply = ()=>{
            const host = region.value;
            if (!host) return;
            const mounted = host.querySelector("sf-i");
            if (mounted) {
                void patchIsland(mounted, props.props);
                return;
            }
            const marker = document.createElement("sf-i");
            marker.id = id;
            marker.setAttribute("data-sf-module", props.module);
            const script = document.createElement("script");
            script.type = "application/json";
            script.setAttribute("data-sf-props", id);
            script.textContent = JSON.stringify(encodeValue(props.props));
            host.append(marker, script);
            scan(host);
        };
        onMounted(apply);
        onUpdated(apply);
        return ()=>h("sf-s", {
                ref: region,
                "data-sf-island": "",
                "data-sf-when": props.when
            });
    }
});
export const Await = defineComponent({
    name: "SfAwait",
    props: {
        resolve: {
            type: null,
            required: true
        }
    },
    setup (props, { slots }) {
        const settled = shallowRef(null);
        const follow = (given)=>{
            if (given === null || typeof given !== "object" || typeof given.then !== "function") {
                settled.value = {
                    value: given
                };
                return;
            }
            settled.value = null;
            void given.then((value)=>{
                if (props.resolve === given) settled.value = {
                    value
                };
            });
        };
        follow(props.resolve);
        watch(()=>props.resolve, follow);
        return ()=>settled.value === null ? slots.fallback?.() : slots.default?.({
                value: settled.value.value
            });
    }
});
export const Link = defineComponent({
    name: "SfLink",
    inheritAttrs: false,
    setup (_, { attrs, slots }) {
        const anchor = ref(null);
        provide(LINK, anchor);
        return ()=>h("a", {
                ...linkAttributes(attrs),
                ref: anchor
            }, slots.default?.());
    }
});
export const Embed = defineComponent({
    name: "SfEmbed",
    inheritAttrs: false,
    setup (_, { attrs }) {
        return ()=>{
            const props = attrs;
            const parts = embedParts(props);
            const face = [
                ...parts.still ? [
                    h("img", parts.still)
                ] : [],
                h("span", parts.title, props.title),
                h("span", parts.play, "\u25B6")
            ];
            return h("div", parts.outer, [
                h("button", parts.button, face)
            ]);
        };
    }
});
export const Picture = defineComponent({
    name: "SfPicture",
    inheritAttrs: false,
    setup (_, { attrs }) {
        return ()=>{
            const parts = pictureParts(attrs);
            if (parts === null) return null;
            const { img, sources } = parts;
            if (sources === null) return h("img", img);
            return h("picture", null, [
                ...sources.map((source)=>h("source", source)),
                h("img", img)
            ]);
        };
    }
});
//# sourceMappingURL=vue.js.map
