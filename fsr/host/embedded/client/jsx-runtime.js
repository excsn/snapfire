import { linkAttributes } from "./link.js";
import { pictureParts } from "./picture.js";
import { embedParts } from "./embed.js";
export const Fragment = Symbol.for("sf.fragment");
export function jsx(type, props, key) {
    return {
        type,
        props: props ?? {},
        key
    };
}
export const jsxs = jsx;
export function Link(props) {
    return jsx("a", linkAttributes(props));
}
export function Picture(props) {
    const parts = pictureParts(props);
    if (parts === null) return null;
    const { img, sources } = parts;
    if (sources === null) return jsx("img", img);
    return jsx("picture", {
        children: [
            ...sources.map((source)=>jsx("source", source)),
            jsx("img", img)
        ]
    });
}
export function Place({ name, as = "div", ...attrs }) {
    return jsx(as, {
        ...attrs,
        id: name
    });
}
export function Mount({ when }) {
    return jsx("sf-s", when ? {
        "data-sf-island": "",
        "data-sf-when": when
    } : {
        "data-sf-island": ""
    });
}
export function Embed(props) {
    const parts = embedParts(props);
    const face = [
        ...parts.still ? [
            jsx("img", parts.still)
        ] : [],
        jsx("span", {
            ...parts.title,
            children: props.title
        }),
        jsx("span", {
            ...parts.play,
            children: "\u25B6"
        })
    ];
    return jsx("div", {
        ...parts.outer,
        children: jsx("button", {
            ...parts.button,
            children: face
        })
    });
}
export function Island(props) {
    return jsx(Fragment, {
        children: props.children
    });
}
export function island(component) {
    return component;
}
export function Slot(props) {
    return jsx(Fragment, {
        children: props.children
    });
}
export function createContext(defaultValue) {
    const provide = (props)=>jsx(Fragment, {
            children: props.children
        });
    return Object.assign(provide, {
        __sfContext: defaultValue,
        Provider: provide
    });
}
export function use(context) {
    return context.__sfContext;
}
//# sourceMappingURL=jsx-runtime.js.map
