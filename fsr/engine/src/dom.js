import * as L from "__sf_dom__";

const { document } = L.parseHTML("<!doctype html><html><head></head><body></body></html>");
for (const key of Object.keys(L)) {
  if (/^[A-Z]/.test(key) && !(key in globalThis)) globalThis[key] = L[key];
}
// linkedom's classes carry no `Symbol.toStringTag` and the bundle renames some of them (`Element$1`). A browser answers both with the interface name. Libraries decide by it: Vue makes a value reactive when `Object.prototype.toString` calls it a plain object.
for (const [key, value] of Object.entries(L)) {
  if (!/^[A-Z]/.test(key) || typeof value !== "function" || !value.prototype) continue;
  if (Object.prototype.hasOwnProperty.call(value.prototype, Symbol.toStringTag)) continue;
  Object.defineProperty(value.prototype, Symbol.toStringTag, { configurable: true, value: key });
  Object.defineProperty(value, "name", { configurable: true, value: key });
}
globalThis.document = document;
// A browser defines `firstChild`, `lastChild`, `nextSibling` and `previousSibling` on `Node.prototype`, so a getter read off it answers for every node. linkedom's answers nothing for a node whose own class defines the property, a fragment's `firstChild` among them. Svelte's runtime walks the DOM with the getters it reads off `Node.prototype`.
// Each of the two patches below marks the prototype it changed, so this module running again in one context patches nothing twice.
const WALKERS = Symbol.for("sf.dom.walkers");
const LISTENERS = Symbol.for("sf.dom.listeners");
for (const name of Object.prototype.hasOwnProperty.call(Node.prototype, WALKERS) ? [] : ["firstChild", "lastChild", "nextSibling", "previousSibling"]) {
  const base = Object.getOwnPropertyDescriptor(Node.prototype, name);
  if (!base || !base.get) continue;
  Object.defineProperty(Node.prototype, name, {
    configurable: true,
    enumerable: base.enumerable,
    get() {
      for (let proto = Object.getPrototypeOf(this); proto && proto !== Node.prototype; proto = Object.getPrototypeOf(proto)) {
        const own = Object.getOwnPropertyDescriptor(proto, name);
        if (own && own.get) return own.get.call(this);
      }
      return base.get.call(this);
    },
  });
}
if (!Object.prototype.hasOwnProperty.call(Node.prototype, WALKERS)) Object.defineProperty(Node.prototype, WALKERS, { value: true });
// linkedom's style object turns every key into a CSS name, so a symbol key throws where a browser keeps it as an ordinary property. Vue's style patching reads and writes one.
const STYLES = Symbol.for("sf.dom.styles");
{
  let owner = globalThis.HTMLElement.prototype;
  while (owner && !Object.prototype.hasOwnProperty.call(owner, "style")) owner = Object.getPrototypeOf(owner);
  const base = owner && Object.getOwnPropertyDescriptor(owner, "style");
  if (base && base.get && !Object.prototype.hasOwnProperty.call(owner, STYLES)) {
    Object.defineProperty(owner, STYLES, { value: true });
    const outer = new WeakMap();
    Object.defineProperty(owner, "style", {
      configurable: true,
      enumerable: base.enumerable,
      get() {
        const style = base.get.call(this);
        let wrapped = outer.get(style);
        if (!wrapped) {
          const symbols = new Map();
          wrapped = new Proxy(style, {
            get: (target, key) => (typeof key !== "symbol" ? Reflect.get(target, key) : symbols.has(key) ? symbols.get(key) : key in target ? Reflect.get(target, key) : undefined),
            set: (target, key, value) => (typeof key === "symbol" ? (symbols.set(key, value), true) : Reflect.set(target, key, value)),
            has: (target, key) => (typeof key === "symbol" ? symbols.has(key) || key in target : key in target),
            deleteProperty: (target, key) => (typeof key === "symbol" ? (symbols.delete(key), true) : Reflect.deleteProperty(target, key)),
          });
          outer.set(style, wrapped);
        }
        return wrapped;
      },
      set: base.set,
    });
  }
}
// linkedom calls a listener with the event's target as `this` where a browser passes the node it was added to, and it has no capture phase, so a capture listener fires in its turn with the others. Svelte's delegated handler takes its root from `this`. Events are dispatched here instead, as a browser does: the target's path, capture from the top, the target, then bubbling, each listener called with its own node. Calling a listener directly also keeps two of linkedom's frames off every dispatch, which a deep handler chain needs.
{
  let owner = Node.prototype;
  while (owner && !Object.prototype.hasOwnProperty.call(owner, "dispatchEvent")) owner = Object.getPrototypeOf(owner);
  if (owner && !Object.prototype.hasOwnProperty.call(owner, LISTENERS)) {
    Object.defineProperty(owner, LISTENERS, { value: true });
    const tables = new WeakMap();
    const captureOf = (options) => (typeof options === "boolean" ? options : !!(options && options.capture));
    const listenersOf = (target, type, create) => {
      let byType = tables.get(target);
      if (!byType) {
        if (!create) return undefined;
        byType = new Map();
        tables.set(target, byType);
      }
      if (!byType.has(type) && create) byType.set(type, []);
      return byType.get(type);
    };
    owner.addEventListener = function (type, listener, options) {
      if (!listener) return;
      const capture = captureOf(options);
      const list = listenersOf(this, type, true);
      if (list.some((entry) => entry.listener === listener && entry.capture === capture)) return;
      list.push({ listener, capture, once: !!(options && typeof options === "object" && options.once), removed: false });
    };
    owner.removeEventListener = function (type, listener, options) {
      const list = listenersOf(this, type, false);
      if (!list) return;
      const capture = captureOf(options);
      const at = list.findIndex((entry) => entry.listener === listener && entry.capture === capture);
      if (at === -1) return;
      list[at].removed = true;
      list.splice(at, 1);
    };
    const invoke = (event, node, phase, wanted) => {
      const list = listenersOf(node, event.type, false);
      if (!list || list.length === 0) return;
      event.currentTarget = node;
      event.eventPhase = phase;
      for (const entry of list.slice()) {
        if (entry.removed || !wanted(entry)) continue;
        if (entry.once) node.removeEventListener(event.type, entry.listener, entry.capture);
        if (typeof entry.listener === "function") entry.listener.call(node, event);
        else entry.listener.handleEvent(event);
        if (event._stopImmediatePropagationFlag) return;
      }
    };
    owner.dispatchEvent = function (event) {
      const path = [];
      for (let node = this; node; node = node._getParent ? node._getParent() : null) path.push(node);
      event.target = this;
      event._path = path.map((node) => ({ currentTarget: node, target: this }));
      try {
        for (let i = path.length - 1; i > 0 && !event.cancelBubble; i--) invoke(event, path[i], event.CAPTURING_PHASE, (entry) => entry.capture);
        if (!event.cancelBubble) invoke(event, this, event.AT_TARGET, (entry) => entry.capture);
        if (!event.cancelBubble && !event._stopImmediatePropagationFlag) invoke(event, this, event.AT_TARGET, (entry) => !entry.capture);
        if (event.bubbles) for (let i = 1; i < path.length && !event.cancelBubble; i++) invoke(event, path[i], event.BUBBLING_PHASE, (entry) => !entry.capture);
      } finally {
        event.currentTarget = null;
        event.eventPhase = event.NONE;
        event._path = [];
      }
      return !event.defaultPrevented;
    };
  }
}
// React decides at import whether `input` events exist by asking the document for `oninput`; without it React falls back to a polyfill that only watches the focused element on keyup, so a controlled text input never sees a change.
const documentProto = Object.getPrototypeOf(document);
if (!("oninput" in documentProto)) documentProto.oninput = null;
// linkedom's `document.title` reads nothing from a parsed document; the navigator sets it on every route change.
Object.defineProperty(documentProto, "title", {
  configurable: true,
  get() {
    return this.querySelector("title")?.textContent ?? "";
  },
  set(value) {
    let el = this.querySelector("title");
    if (!el) {
      el = this.createElement("title");
      (this.head ?? this.documentElement).appendChild(el);
    }
    el.textContent = String(value);
  },
});
// linkedom defines no `readyState`, and a document the runner parsed in one call has no loading phase to be in: code that defers work to `DOMContentLoaded` would wait for an event nothing dispatches.
if (!("readyState" in documentProto)) documentProto.readyState = "complete";
globalThis.window = globalThis;
globalThis.self = globalThis;
if (typeof globalThis.UIEvent !== "function") globalThis.UIEvent = class UIEvent extends Event {};
if (typeof globalThis.MouseEvent !== "function") globalThis.MouseEvent = class MouseEvent extends globalThis.UIEvent {};
if (typeof globalThis.KeyboardEvent !== "function") {
  globalThis.KeyboardEvent = class KeyboardEvent extends globalThis.UIEvent {
    constructor(type, init = {}) {
      super(type, init);
      this.key = init.key ?? "";
      this.code = init.code ?? "";
    }
  };
}
if (typeof globalThis.FocusEvent !== "function") globalThis.FocusEvent = class FocusEvent extends globalThis.UIEvent {};
if (typeof globalThis.InputEvent !== "function") globalThis.InputEvent = class InputEvent extends globalThis.UIEvent {};
// linkedom hides a closed shadow root from everything, `ElementInternals` included, where a browser hands it to the element's own internals.
const ROOTS = new WeakMap();
{
  let owner = globalThis.HTMLElement.prototype;
  while (owner && !Object.prototype.hasOwnProperty.call(owner, "attachShadow")) owner = Object.getPrototypeOf(owner);
  if (owner) {
    const attachShadow = owner.attachShadow;
    owner.attachShadow = function (init) {
      const root = attachShadow.call(this, init);
      ROOTS.set(this, root);
      return root;
    };
  }
}
// linkedom's parser keeps a `<template shadowrootmode>` as a child. A browser's parser attaches it as the element's shadow root, as does its `setHTMLUnsafe`.
const declareShadowRoots = (root) => {
  for (const template of Array.from(root.querySelectorAll("template[shadowrootmode]"))) {
    const mode = template.getAttribute("shadowrootmode");
    const host = template.parentElement;
    if ((mode !== "open" && mode !== "closed") || !host || !root.contains(template) || ROOTS.has(host)) continue;
    const shadow = host.attachShadow({ mode, delegatesFocus: template.hasAttribute("shadowrootdelegatesfocus"), clonable: template.hasAttribute("shadowrootclonable"), serializable: template.hasAttribute("shadowrootserializable") });
    for (const node of Array.from(template.childNodes)) shadow.appendChild(node);
    template.remove();
    declareShadowRoots(shadow);
  }
};
if (typeof globalThis.Element.prototype.setHTMLUnsafe !== "function") {
  globalThis.Element.prototype.setHTMLUnsafe = function (html) {
    this.innerHTML = String(html);
    declareShadowRoots(this);
  };
}
// linkedom has no `attachInternals`. A form-associated custom element calls it as it is constructed and gives its form a value through `setFormValue`.
const INTERNALS = new WeakMap();
if (globalThis.HTMLElement && typeof globalThis.HTMLElement.prototype.attachInternals !== "function") {
  class ElementInternals {
    constructor(element) {
      this._element = element;
      this._value = null;
      this._validity = { valid: true };
      this._message = "";
      this.states = new Set();
    }
    get form() {
      return this._element.closest("form");
    }
    get labels() {
      return [];
    }
    get shadowRoot() {
      return ROOTS.get(this._element) ?? null;
    }
    get willValidate() {
      return true;
    }
    get validity() {
      return this._validity;
    }
    get validationMessage() {
      return this._message;
    }
    setFormValue(value) {
      this._value = value;
    }
    setValidity(flags = {}, message = "") {
      const invalid = Object.values(flags).some(Boolean);
      this._validity = { ...flags, valid: !invalid };
      this._message = invalid ? String(message) : "";
    }
    checkValidity() {
      return this._validity.valid;
    }
    reportValidity() {
      return this._validity.valid;
    }
  }
  globalThis.ElementInternals = ElementInternals;
  globalThis.HTMLElement.prototype.attachInternals = function () {
    if (INTERNALS.has(this)) throw new Error("attachInternals: already attached");
    const internals = new ElementInternals(this);
    INTERNALS.set(this, internals);
    return internals;
  };
}
if (typeof globalThis.FormData !== "function") {
  // linkedom has no FormData. A form handler reading its own submission is
  // ordinary. Named controls only, in tree order, which is what a submission
  // carries: a checkbox or radio contributes when checked, a disabled control
  // never does and a multiple select contributes every selected option. A
  // form-associated custom element contributes what it gave `setFormValue`.
  globalThis.FormData = class FormData {
    constructor(form) {
      this._entries = [];
      if (!form) return;
      for (const el of form.querySelectorAll("*")) {
        const name = el.getAttribute("name");
        if (!name || el.disabled || el.hasAttribute("disabled")) continue;
        const internals = INTERNALS.get(el);
        if (internals) {
          if (!el.constructor.formAssociated || internals._value == null) continue;
          if (internals._value instanceof FormData) for (const entry of internals._value.entries()) this._entries.push(entry);
          else this._entries.push([name, String(internals._value)]);
          continue;
        }
        if (el.tagName !== "INPUT" && el.tagName !== "TEXTAREA" && el.tagName !== "SELECT") continue;
        const type = (el.getAttribute("type") || "").toLowerCase();
        if ((type === "checkbox" || type === "radio") && !el.checked) continue;
        if (el.tagName === "SELECT" && el.multiple) {
          for (const option of el.querySelectorAll("option")) {
            if (option.selected) this._entries.push([name, String(option.value)]);
          }
          continue;
        }
        this._entries.push([name, String(el.value ?? "")]);
      }
    }
    get(name) {
      const found = this._entries.find(([key]) => key === name);
      return found ? found[1] : null;
    }
    getAll(name) {
      return this._entries.filter(([key]) => key === name).map(([, value]) => value);
    }
    has(name) {
      return this._entries.some(([key]) => key === name);
    }
    append(name, value) {
      this._entries.push([String(name), String(value)]);
    }
    set(name, value) {
      const at = this._entries.findIndex(([key]) => key === name);
      const entry = [String(name), String(value)];
      if (at === -1) this._entries.push(entry);
      else this._entries[at] = entry;
    }
    delete(name) {
      this._entries = this._entries.filter(([key]) => key !== name);
    }
    keys() {
      return this._entries.map(([key]) => key)[Symbol.iterator]();
    }
    values() {
      return this._entries.map(([, value]) => value)[Symbol.iterator]();
    }
    entries() {
      return this._entries.map((pair) => pair.slice())[Symbol.iterator]();
    }
    forEach(f, thisArg) {
      for (const [key, value] of this._entries) f.call(thisArg, value, key, this);
    }
    [Symbol.iterator]() {
      return this.entries();
    }
  };
}
globalThis.addEventListener = (...a) => globalThis.document.addEventListener(...a);
globalThis.removeEventListener = (...a) => globalThis.document.removeEventListener(...a);
globalThis.dispatchEvent = (event) => globalThis.document.dispatchEvent(event);
if (new globalThis.MouseEvent("click").button !== 0) {
  const Base = globalThis.MouseEvent;
  globalThis.MouseEvent = class MouseEvent extends Base {
    constructor(type, init = {}) {
      super(type, init);
      this.button = init.button ?? 0;
      this.buttons = init.buttons ?? 0;
      this.clientX = init.clientX ?? 0;
      this.clientY = init.clientY ?? 0;
      this.metaKey = !!init.metaKey;
      this.ctrlKey = !!init.ctrlKey;
      this.shiftKey = !!init.shiftKey;
      this.altKey = !!init.altKey;
    }
  };
}
// A browser adopts a node inserted from another document: the node takes the new one as its owner. linkedom does not. A module that captured `document` at import keeps creating nodes in the first page's document (Vue's runtime does), so without adoption the focus such a node records lands on that document.
const INSERTS = ["appendChild", "insertBefore", "replaceChild", "append", "prepend", "before", "after", "replaceWith", "replaceChildren"];
// linkedom fetches nothing, so a stylesheet link put in the document never loads. A browser fires `load` once the sheet arrives, which a navigation adding a page's sheets waits for.
const loading = new WeakSet();
const stylesheetLinks = (node) => {
  if (!node || typeof node !== "object" || node.nodeType !== 1 && node.nodeType !== 11) return [];
  const own = node.nodeType === 1 && node.localName === "link" && /(^|\s)stylesheet(\s|$)/i.test(node.getAttribute("rel") ?? "") ? [node] : [];
  return [...own, ...Array.from(node.querySelectorAll?.("link[rel~=stylesheet]") ?? [])];
};
const adopt = (node, doc) => {
  node.ownerDocument = doc;
  for (let child = node.firstChild; child; child = child.nextSibling) adopt(child, doc);
};
if (typeof document.createElement === "function") {
  const adopting = new Map();
  const wrappers = new WeakSet();
  for (const sample of [document, document.createElement("div"), document.createTextNode(""), document.createComment(""), document.createDocumentFragment()]) {
    for (let proto = Object.getPrototypeOf(sample); proto && proto !== Object.prototype; proto = Object.getPrototypeOf(proto)) {
      for (const name of INSERTS) {
        const own = Object.getOwnPropertyDescriptor(proto, name);
        if (!own || typeof own.value !== "function" || wrappers.has(own.value)) continue;
        let wrapper = adopting.get(own.value);
        if (!wrapper) {
          const insert = own.value;
          wrapper = function (...nodes) {
            const doc = this.nodeType === 9 ? this : this.ownerDocument;
            for (const node of nodes) {
              if (node && typeof node === "object" && node.ownerDocument && node.ownerDocument !== doc) adopt(node, doc);
            }
            const sheets = nodes.flatMap(stylesheetLinks);
            const radios = nodes.flatMap(checkedRadios);
            const result = insert.apply(this, nodes);
            for (const radio of radios) if (radio.isConnected && radio.checked) uncheckGroup(radio);
            for (const link of sheets) {
              if (!link.isConnected || loading.has(link)) continue;
              loading.add(link);
              queueMicrotask(() => {
                loading.delete(link);
                link.dispatchEvent(new Event("load"));
              });
            }
            return result;
          };
          adopting.set(insert, wrapper);
          wrappers.add(wrapper);
        }
        Object.defineProperty(proto, name, { ...own, value: wrapper });
      }
    }
  }
}
// linkedom's parser makes a text node of its own of each character reference, so `a &lt; b` is three. A browser makes one, which is what a framework hydrating the text expects. A template keeps its nodes apart in linkedom.
const oneText = (root) => {
  root.normalize();
  for (const template of root.querySelectorAll?.("template") ?? []) template.content?.normalize();
};
const TEXTS = Symbol.for("sf.dom.texts");
if (!Object.prototype.hasOwnProperty.call(globalThis.Element.prototype, TEXTS)) {
  Object.defineProperty(globalThis.Element.prototype, TEXTS, { value: true });
  for (let owner = globalThis.HTMLTemplateElement?.prototype ?? globalThis.Element.prototype; owner && owner !== Object.prototype; owner = Object.getPrototypeOf(owner)) {
    const base = Object.getOwnPropertyDescriptor(owner, "innerHTML");
    if (!base?.set) continue;
    Object.defineProperty(owner, "innerHTML", {
      ...base,
      set(html) {
        base.set.call(this, html);
        if (String(html).includes("&")) oneText(this.localName === "template" && this.content ? this.content : this);
      },
    });
  }
  // linkedom writes a `class` back from its tokens, so `class="row "` loses its space. A browser keeps the attribute as written until a token changes.
  for (const owner of [globalThis.Element.prototype, globalThis.SVGElement?.prototype]) {
    const base = owner && Object.getOwnPropertyDescriptor(owner, "className");
    if (!base?.set) continue;
    Object.defineProperty(owner, "className", {
      ...base,
      // linkedom's `getAttribute("class")` reads this.
      get: owner === globalThis.Element.prototype ? function () { return this.getAttributeNode("class")?.value ?? ""; } : base.get,
      set(value) {
        base.set.call(this, value);
        const written = this.getAttributeNode("class");
        const held = written && Object.getOwnPropertySymbols(written).find((key) => key.description === "value");
        if (held) written[held] = String(value);
      },
    });
  }
}
// linkedom keeps the custom element registry on each document while the modules that define elements run once, so every page takes the first registry and has its elements upgraded against it.
const registry = typeof document.createElement === "function" ? document.defaultView?.customElements : undefined;
const registryKey = registry ? Object.getOwnPropertySymbols(document).find((key) => document[key] === registry) : undefined;
// A browser reports a constructor that throws during an upgrade and goes on; linkedom lets it escape `define`, which aborts the module defining the element.
if (registry) {
  const registryProto = Object.getPrototypeOf(registry);
  // A load evaluates the page's own modules again, as a browser does on a new page, so a definition met again replaces the one before it where linkedom would refuse.
  const define = registryProto.define;
  registryProto.define = function (name, Class, options) {
    if (this.registry instanceof Map && this.registry.has(name) && this.registry.get(name).Class !== Class) this.registry.delete(name);
    return define.call(this, name, Class, options);
  };
  const upgrade = registryProto.upgrade;
  registryProto.upgrade = function (element) {
    try {
      return upgrade.call(this, element);
    } catch (err) {
      console.error(err);
    }
  };
}
// In a browser a page's modules run again and take the new document. Here they stay loaded, so a document one of them still holds answers its lookups from the page showing now.
const LOOKUPS = ["querySelector", "querySelectorAll", "getElementById", "getElementsByClassName", "getElementsByTagName", "getElementsByName"];
const retire = (doc) => {
  for (const name of LOOKUPS) {
    if (typeof doc[name] === "function") Object.defineProperty(doc, name, { configurable: true, value: (...args) => globalThis.document[name](...args) });
  }
  for (const name of ["body", "head", "activeElement"]) Object.defineProperty(doc, name, { configurable: true, get: () => globalThis.document[name] });
};
globalThis.__sf.load = (html, url) => {
  globalThis.__sf_location(url);
  globalThis.history.restart();
  const page = L.parseHTML(String(html)).document;
  oneText(page);
  declareShadowRoots(page);
  retire(globalThis.document);
  globalThis.document = page;
  if (registryKey) {
    page[registryKey] = registry;
    registry.ownerDocument = page;
  }
  selectable(globalThis.document);
  const nested = globalThis.document.documentElement.querySelector("html");
  if (nested) {
    for (const name of nested.getAttributeNames()) globalThis.document.documentElement.setAttribute(name, nested.getAttribute(name));
    // The segment comment ahead of `<html>` makes linkedom nest the document's element under an empty head and body of its own; a browser's parser does not.
    const head = nested.querySelector("head");
    if (head) {
      const body = page.body;
      Object.defineProperty(page, "head", { configurable: true, get: () => head });
      Object.defineProperty(page, "body", { configurable: true, get: () => body });
    }
  }
};
// Upgrades the elements of the page showing that a definition still names, once the page's own modules have run again and defined theirs: what is left is defined by a module that ran once, a package's.
globalThis.__sf.upgrade = () => {
  if (!registry || !registry.active) return;
  for (const el of globalThis.document.querySelectorAll("*")) if (registry.get(el.localName)) registry.upgrade(el);
};
// linkedom binds its MutationObserver to one document and a test loads a document per page, so the global observes the one showing when it is made.
if (typeof globalThis.MutationObserver !== "function") {
  globalThis.MutationObserver = class MutationObserver {
    constructor(callback) {
      return new globalThis.document.defaultView.MutationObserver(callback);
    }
  };
}
globalThis.IntersectionObserver = class IntersectionObserver {
  constructor(cb) {
    this.cb = cb;
  }
  observe(el) {
    setTimeout(() => this.cb([{ isIntersecting: true, target: el }]), 0);
  }
  disconnect() {}
  unobserve() {}
};
globalThis.requestIdleCallback = (fn) => setTimeout(fn, 0);
// linkedom keeps the custom element registry on `document.defaultView`; a module reads it as a global and the document is replaced on every load.
if (!("customElements" in globalThis)) {
  Object.defineProperty(globalThis, "customElements", { configurable: true, get: () => globalThis.document.defaultView.customElements });
}
// linkedom has no XPath. A library that compiles an expression at import, htmx for one, gets one that matches nothing.
if (typeof globalThis.XPathEvaluator !== "function") {
  globalThis.XPathEvaluator = class XPathEvaluator {
    createExpression() {
      return { evaluate: () => ({ iterateNext: () => null }) };
    }
  };
}
// linkedom has no constructable stylesheet. htmx 4 builds one at import and adopts it on the document; nothing here lays out, so the rules are held as text.
if (typeof globalThis.CSSStyleSheet !== "function") {
  const rulesOf = (text) => text.split("}").map((rule) => rule.trim()).filter(Boolean).map((rule) => ({ cssText: `${rule}}` }));
  globalThis.CSSStyleSheet = class CSSStyleSheet {
    constructor() {
      this.cssRules = [];
    }
    replaceSync(text) {
      this.cssRules = rulesOf(String(text));
    }
    replace(text) {
      this.replaceSync(text);
      return Promise.resolve(this);
    }
    insertRule(rule, index = 0) {
      this.cssRules.splice(index, 0, ...rulesOf(String(rule)));
      return index;
    }
    deleteRule(index) {
      this.cssRules.splice(index, 1);
    }
  };
}
// QuickJS has no abort controller. htmx 4 makes one for every request; the runner's fetch answers before any abort could reach it, so a signal only records that it was aborted.
if (typeof globalThis.AbortController !== "function") {
  class AbortSignal {
    constructor() {
      this.aborted = false;
      this.reason = undefined;
      this.onabort = null;
      this.listeners = [];
    }
    addEventListener(type, listener) {
      if (type === "abort") this.listeners.push(listener);
    }
    removeEventListener(type, listener) {
      if (type === "abort") this.listeners = this.listeners.filter((held) => held !== listener);
    }
    throwIfAborted() {
      if (this.aborted) throw this.reason;
    }
    static abort(reason) {
      const controller = new AbortController();
      controller.abort(reason);
      return controller.signal;
    }
    static timeout(ms) {
      const controller = new AbortController();
      setTimeout(() => controller.abort(new Error("signal timed out")), ms);
      return controller.signal;
    }
    static any(signals) {
      const controller = new AbortController();
      for (const signal of signals) {
        if (signal.aborted) controller.abort(signal.reason);
        else signal.addEventListener("abort", () => controller.abort(signal.reason));
      }
      return controller.signal;
    }
  }
  class AbortController {
    constructor() {
      this.signal = new AbortSignal();
    }
    abort(reason = new Error("aborted")) {
      const signal = this.signal;
      if (signal.aborted) return;
      signal.aborted = true;
      signal.reason = reason;
      const event = { type: "abort", target: signal };
      if (typeof signal.onabort === "function") signal.onabort(event);
      for (const listener of signal.listeners) listener(event);
    }
  }
  globalThis.AbortSignal = AbortSignal;
  globalThis.AbortController = AbortController;
}
if (!("adoptedStyleSheets" in documentProto)) {
  const ADOPTED = new WeakMap();
  Object.defineProperty(documentProto, "adoptedStyleSheets", {
    configurable: true,
    get() {
      return ADOPTED.get(this) ?? [];
    },
    set(sheets) {
      ADOPTED.set(this, [...sheets]);
    },
  });
}
const rect =() => ({ x: 0, y: 0, width: 0, height: 0, top: 0, left: 0, right: 0, bottom: 0 });
const layout = {
  getClientRects: { value: () => [], writable: true },
  getBoundingClientRect: { value: rect, writable: true },
  scrollIntoView: { value: () => {}, writable: true },
  offsetWidth: { get: () => 0 },
  offsetHeight: { get: () => 0 },
  offsetTop: { get: () => 0 },
  offsetLeft: { get: () => 0 },
  clientWidth: { get: () => 0 },
  clientHeight: { get: () => 0 },
  scrollWidth: { get: () => 0 },
  scrollHeight: { get: () => 0 },
  scrollTop: { get: () => 0, set: () => {} },
  scrollLeft: { get: () => 0, set: () => {} },
};
for (const [name, descriptor] of Object.entries(layout)) {
  if (!(name in globalThis.Element.prototype)) Object.defineProperty(globalThis.Element.prototype, name, { configurable: true, ...descriptor });
}
// A browser lowercases an attribute name given to an HTML element of an HTML document, so `getAttribute("autoComplete")` finds `autocomplete`; linkedom takes the name as written. React's hydration asks for an attribute in its own spelling. linkedom gives an XML document's elements the XHTML namespace too, so the document decides.
const HTML_NS = "http://www.w3.org/1999/xhtml";
for (const method of ["getAttribute", "getAttributeNode", "hasAttribute", "removeAttribute", "setAttribute", "toggleAttribute"]) {
  const own = globalThis.Element.prototype[method];
  if (typeof own !== "function") continue;
  globalThis.Element.prototype[method] = function (name, ...rest) {
    const html = this.namespaceURI === HTML_NS && documentProto.isPrototypeOf(this.ownerDocument);
    return own.call(this, html ? String(name).toLowerCase() : name, ...rest);
  };
}
if (typeof globalThis.HTMLElement.prototype.click !== "function") {
  globalThis.HTMLElement.prototype.click = function () {
    this.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
  };
}
// linkedom tracks no focus. `document.activeElement` is the element `focus()`
// last reached while it is still in the document, else the body; `focus` and
// `blur` move it and dispatch what a browser does, `focusin` and `focusout`
// bubbling, since React listens for those.
const FOCUSED = Symbol("sf.focused");
Object.defineProperty(documentProto, "activeElement", {
  configurable: true,
  get() {
    const el = this[FOCUSED];
    return el && el.isConnected ? el : (this.body ?? null);
  },
});
if (!("hasFocus" in documentProto)) documentProto.hasFocus = () => true;
const focusEvent = (type, bubbles, related) => {
  const event = new globalThis.FocusEvent(type, { bubbles, cancelable: false });
  Object.defineProperty(event, "relatedTarget", { value: related, configurable: true });
  return event;
};
globalThis.HTMLElement.prototype.focus = function () {
  const doc = this.ownerDocument;
  const was = doc[FOCUSED] && doc[FOCUSED].isConnected ? doc[FOCUSED] : null;
  if (was === this || !this.isConnected) return;
  doc[FOCUSED] = this;
  if (was) {
    was.dispatchEvent(focusEvent("blur", false, this));
    was.dispatchEvent(focusEvent("focusout", true, this));
  }
  this.dispatchEvent(focusEvent("focus", false, was));
  this.dispatchEvent(focusEvent("focusin", true, was));
};
globalThis.HTMLElement.prototype.blur = function () {
  const doc = this.ownerDocument;
  if (doc[FOCUSED] !== this) return;
  doc[FOCUSED] = null;
  this.dispatchEvent(focusEvent("blur", false, null));
  this.dispatchEvent(focusEvent("focusout", true, null));
};
// linkedom keeps an input's value in its `value` attribute, so setting one
// sets the other. A browser keeps them apart once the value is set: the
// attribute is the default the markup gave and the property is what the
// control holds, so the markup can change under someone typing without
// taking what they typed.
const HELD = Symbol("sf.value");
const inputValue = globalThis.HTMLInputElement && Object.getOwnPropertyDescriptor(globalThis.HTMLInputElement.prototype, "value");
if (inputValue?.get && inputValue.set) {
  Object.defineProperty(globalThis.HTMLInputElement.prototype, "value", {
    configurable: true,
    get() {
      return HELD in this ? this[HELD] : inputValue.get.call(this);
    },
    set(value) {
      this[HELD] = value === null || value === undefined ? "" : String(value);
    },
  });
}
// A textarea holds what was typed apart from its text, which is its default.
if (globalThis.HTMLTextAreaElement) {
  Object.defineProperty(globalThis.HTMLTextAreaElement.prototype, "value", {
    configurable: true,
    get() {
      return HELD in this ? this[HELD] : this.textContent ?? "";
    },
    set(value) {
      this[HELD] = value === null || value === undefined ? "" : String(value);
    },
  });
}
// An input with no `type` or with one a browser does not know is a text
// input. linkedom answers the attribute as it stands. React reads `type` to
// decide whether an `input` event is a change.
const INPUT_TYPES = new Set(["button", "checkbox", "color", "date", "datetime-local", "email", "file", "hidden", "image", "month", "number", "password", "radio", "range", "reset", "search", "submit", "tel", "text", "time", "url", "week"]);
if (globalThis.HTMLInputElement) {
  Object.defineProperty(globalThis.HTMLInputElement.prototype, "type", {
    configurable: true,
    get() {
      const type = (this.getAttribute("type") ?? "").toLowerCase();
      return INPUT_TYPES.has(type) ? type : "text";
    },
    set(value) {
      this.setAttribute("type", String(value));
    },
  });
}
// linkedom tracks no selection. React reads the focused control's on every
// event. A text control's selection is its caret, at the end of its value
// unless `setSelectionRange` moved it; anywhere else the document's
// selection is empty.
const SELECTION = Symbol("sf.selection");
for (const Ctor of [globalThis.HTMLInputElement, globalThis.HTMLTextAreaElement]) {
  if (!Ctor || "selectionStart" in Ctor.prototype) continue;
  const length = (el) => String(el.value ?? "").length;
  Object.defineProperty(Ctor.prototype, "selectionStart", {
    configurable: true,
    get() {
      return this[SELECTION]?.[0] ?? length(this);
    },
    set(start) {
      this[SELECTION] = [Number(start), this.selectionEnd];
    },
  });
  Object.defineProperty(Ctor.prototype, "selectionEnd", {
    configurable: true,
    get() {
      return this[SELECTION]?.[1] ?? length(this);
    },
    set(end) {
      this[SELECTION] = [this.selectionStart, Number(end)];
    },
  });
  Ctor.prototype.setSelectionRange = function (start, end) {
    this[SELECTION] = [Number(start), Number(end)];
  };
  if (typeof Ctor.prototype.select !== "function") {
    Ctor.prototype.select = function () {
      this[SELECTION] = [0, length(this)];
    };
  }
}
const emptySelection = { anchorNode: null, anchorOffset: 0, focusNode: null, focusOffset: 0, rangeCount: 0, isCollapsed: true, type: "None", removeAllRanges() {}, addRange() {}, collapse() {}, extend() {}, toString: () => "" };
const selectable = (doc) => {
  const view = doc.defaultView;
  if (view && typeof view.getSelection !== "function") {
    try {
      view.getSelection = () => emptySelection;
    } catch {}
  }
};
if (typeof globalThis.getSelection !== "function") globalThis.getSelection = () => emptySelection;
if (typeof documentProto.getSelection !== "function") documentProto.getSelection = () => emptySelection;
selectable(document);
// linkedom makes a dialog and a details plain HTMLElements, with no `open`. A
// browser's is a boolean that reflects the attribute. Vue sets it as a
// property for that reason. Any other element keeps the attribute as written.
const OPENS = new Set(["dialog", "details"]);
if (globalThis.HTMLElement && !("open" in globalThis.HTMLElement.prototype)) {
  Object.defineProperty(globalThis.HTMLElement.prototype, "open", {
    configurable: true,
    get() {
      return OPENS.has(this.localName) ? this.hasAttribute("open") : this.getAttribute("open") ?? undefined;
    },
    set(value) {
      if (!OPENS.has(this.localName)) this.setAttribute("open", String(value));
      else if (value) this.setAttribute("open", "");
      else this.removeAttribute("open");
    },
  });
}
// linkedom has no `defaultValue`. A browser's input reflects its `value`
// attribute and a textarea's is its text. Vue's v-model reads it as it
// creates a control.
if (globalThis.HTMLInputElement && !("defaultValue" in globalThis.HTMLInputElement.prototype)) {
  Object.defineProperty(globalThis.HTMLInputElement.prototype, "defaultValue", {
    configurable: true,
    get() {
      return this.getAttribute("value") ?? "";
    },
    set(value) {
      this.setAttribute("value", String(value));
    },
  });
}
if (globalThis.HTMLTextAreaElement && !("defaultValue" in globalThis.HTMLTextAreaElement.prototype)) {
  Object.defineProperty(globalThis.HTMLTextAreaElement.prototype, "defaultValue", {
    configurable: true,
    get() {
      return this.textContent ?? "";
    },
    set(value) {
      this.textContent = String(value);
    },
  });
}
// linkedom's button has no `value`. A browser's reflects the attribute and a
// click carries it as the target's value.
if (globalThis.HTMLButtonElement && !Object.getOwnPropertyDescriptor(globalThis.HTMLButtonElement.prototype, "value")) {
  Object.defineProperty(globalThis.HTMLButtonElement.prototype, "value", {
    configurable: true,
    get() {
      return this.getAttribute("value") ?? "";
    },
    set(value) {
      this.setAttribute("value", String(value));
    },
  });
}
// linkedom's select reads its value from the `selected` attribute alone and
// takes none. A browser's answers the selected option's value (the first
// option's for a single select with none selected). Setting it selects the
// first option of that value. An option without a `value` attribute is worth
// its text with whitespace collapsed.
if (globalThis.HTMLOptionElement) {
  const proto = globalThis.HTMLOptionElement.prototype;
  const base = Object.getOwnPropertyDescriptor(proto, "value");
  Object.defineProperty(proto, "value", {
    configurable: true,
    get() {
      return this.hasAttribute("value") ? this.getAttribute("value") : (this.textContent ?? "").replace(/[ \t\n\f\r]+/g, " ").trim();
    },
    set(value) {
      if (base && base.set) base.set.call(this, value);
      else this.setAttribute("value", String(value));
    },
  });
}
if (globalThis.HTMLOptionElement && !Object.getOwnPropertyDescriptor(globalThis.HTMLOptionElement.prototype, "text")) {
  Object.defineProperty(globalThis.HTMLOptionElement.prototype, "text", {
    configurable: true,
    get() {
      return (this.textContent ?? "").replace(/[ \t\n\f\r]+/g, " ").trim();
    },
    set(text) {
      this.textContent = String(text);
    },
  });
}
// linkedom has no `Option`. A browser's makes an option element with the
// text, the value and the `selected` attribute it is given.
if (typeof globalThis.Option !== "function" && globalThis.HTMLOptionElement) {
  globalThis.Option = function Option(text = "", value, defaultSelected = false, selected = false) {
    const option = document.createElement("option");
    if (text !== "") option.textContent = String(text);
    if (value !== undefined) option.setAttribute("value", String(value));
    if (defaultSelected || selected) option.setAttribute("selected", "");
    return option;
  };
  globalThis.Option.prototype = globalThis.HTMLOptionElement.prototype;
}
if (globalThis.HTMLSelectElement) {
  const proto = globalThis.HTMLSelectElement.prototype;
  const chosen = (select) => {
    const options = [...select.options];
    const marked = options.find((option) => option.selected);
    if (marked || select.multiple || Number(select.getAttribute("size") ?? 0) > 1) return marked ?? null;
    return options.find((option) => !option.disabled) ?? null;
  };
  if (!Object.getOwnPropertyDescriptor(proto, "multiple")) {
    Object.defineProperty(proto, "multiple", { configurable: true, get() { return this.hasAttribute("multiple"); }, set(on) { if (on) this.setAttribute("multiple", ""); else this.removeAttribute("multiple"); } });
  }
  Object.defineProperty(proto, "value", {
    configurable: true,
    get() {
      return chosen(this)?.value ?? "";
    },
    set(value) {
      const wanted = String(value);
      let found = false;
      for (const option of this.options) {
        const take = !found && option.value === wanted;
        if (option.selected !== take) {
          if (take) option.setAttribute("selected", "");
          else option.removeAttribute("selected");
        }
        found = found || take;
      }
    },
  });
  Object.defineProperty(proto, "selectedOptions", {
    configurable: true,
    get() {
      if (this.multiple) return [...this.options].filter((option) => option.selected);
      const option = chosen(this);
      return option ? [option] : [];
    },
  });
  Object.defineProperty(proto, "selectedIndex", {
    configurable: true,
    get() {
      const option = chosen(this);
      return option ? [...this.options].indexOf(option) : -1;
    },
    set(index) {
      [...this.options].forEach((option, i) => {
        if (i === Number(index)) option.setAttribute("selected", "");
        else option.removeAttribute("selected");
      });
    },
  });
}
// linkedom gives no control a `form`. A browser's is the form its `form`
// attribute names by id, else the form it sits in.
for (const name of ["HTMLButtonElement", "HTMLInputElement", "HTMLSelectElement", "HTMLTextAreaElement", "HTMLFieldSetElement", "HTMLOutputElement", "HTMLObjectElement"]) {
  const Ctor = globalThis[name];
  if (!Ctor || "form" in Ctor.prototype) continue;
  Object.defineProperty(Ctor.prototype, "form", {
    configurable: true,
    get() {
      const id = this.getAttribute("form");
      if (id === null) return this.closest("form");
      const named = this.ownerDocument?.getElementById(id);
      return named?.tagName === "FORM" ? named : null;
    },
  });
}
// linkedom has no checkedness. A browser's checkbox or radio is checked by its
// `checked` attribute until `checked` is set. A radio that is set checked or
// connected while checked unchecks every other radio of its group: the same
// name and form in the same tree.
const CHECKED = Symbol("sf.checked");
function uncheckGroup(radio) {
  if (radio.type !== "radio") return;
  const name = radio.getAttribute("name");
  if (!name) return;
  let root = radio;
  while (root.parentNode) root = root.parentNode;
  const form = radio.form;
  for (const other of Array.from(root.querySelectorAll?.("input") ?? [])) {
    if (other !== radio && other.type === "radio" && other.getAttribute("name") === name && other.form === form) other[CHECKED] = false;
  }
}
function checkedRadios(node) {
  if (!node || typeof node !== "object" || (node.nodeType !== 1 && node.nodeType !== 11)) return [];
  const own = node.nodeType === 1 && node.localName === "input" ? [node] : [];
  return [...own, ...Array.from(node.querySelectorAll?.("input") ?? [])].filter((el) => el.type === "radio" && el.checked);
}
if (globalThis.HTMLInputElement && !("checked" in globalThis.HTMLInputElement.prototype)) {
  Object.defineProperty(globalThis.HTMLInputElement.prototype, "checked", {
    configurable: true,
    get() {
      return CHECKED in this ? this[CHECKED] : this.hasAttribute("checked");
    },
    set(value) {
      this[CHECKED] = !!value;
      if (this[CHECKED]) uncheckGroup(this);
    },
  });
  Object.defineProperty(globalThis.HTMLInputElement.prototype, "defaultChecked", {
    configurable: true,
    get() {
      return this.hasAttribute("checked");
    },
    set(value) {
      if (value) this.setAttribute("checked", "");
      else this.removeAttribute("checked");
    },
  });
}
// linkedom never registers its HTMLFormElement for the `form` tag, so a form
// is a plain HTMLElement. The class answers `instanceof` for every element
// whose tag is `form`, and a form's members go on HTMLElement for a form only.
if (globalThis.HTMLFormElement) {
  Object.defineProperty(globalThis.HTMLFormElement, Symbol.hasInstance, {
    configurable: true,
    value: (value) => value instanceof globalThis.HTMLElement && value.tagName === "FORM",
  });
}
// linkedom's form reflects none of its attributes. A browser's `action` is the
// attribute resolved against the document, the document's own URL when there
// is none, and `method` and `enctype` are their keyword, lowercased, with an
// unknown or absent one read as the default. The properties sit on
// HTMLElement, which a form is here, and keep any other element's value as
// an own value would.
const EXPANDOS = new WeakMap();
function reflectOnForm(name, read, write) {
  if (name in globalThis.HTMLElement.prototype) return;
  Object.defineProperty(globalThis.HTMLElement.prototype, name, {
    configurable: true,
    get() {
      if (this.tagName === "FORM") return read(this);
      return EXPANDOS.get(this)?.[name];
    },
    set(value) {
      if (this.tagName === "FORM") return write(this, value);
      const own = EXPANDOS.get(this) ?? {};
      own[name] = value;
      EXPANDOS.set(this, own);
    },
  });
}
const keyword = (attribute, allowed, fallback) => (form) => {
  const value = (form.getAttribute(attribute) ?? "").toLowerCase();
  return allowed.includes(value) ? value : fallback;
};
reflectOnForm(
  "action",
  (form) => {
    const base = globalThis.location?.href ?? "about:blank";
    const action = form.getAttribute("action");
    if (action === null || action === "") return base;
    try {
      return new URL(action, base).href;
    } catch {
      return action;
    }
  },
  (form, value) => form.setAttribute("action", String(value)),
);
reflectOnForm("method", keyword("method", ["get", "post", "dialog"], "get"), (form, value) => form.setAttribute("method", String(value)));
reflectOnForm(
  "enctype",
  keyword("enctype", ["application/x-www-form-urlencoded", "multipart/form-data", "text/plain"], "application/x-www-form-urlencoded"),
  (form, value) => form.setAttribute("enctype", String(value)),
);
reflectOnForm("noValidate", (form) => form.hasAttribute("novalidate"), (form, value) => (value ? form.setAttribute("novalidate", "") : form.removeAttribute("novalidate")));
// linkedom runs no animation, so an element and the document have none.
if (typeof globalThis.Element?.prototype.getAnimations !== "function") {
  globalThis.Element.prototype.getAnimations = function () {
    return [];
  };
}
if (typeof document.getAnimations !== "function") {
  Object.getPrototypeOf(document).getAnimations = function () {
    return [];
  };
}
// linkedom has no constraint validation. A browser's control is checked against
// `required`, its type, `pattern`, `min` and `max` and the message
// `setCustomValidity` gave it. A disabled control, a read-only one and an input
// of a type that posts nothing a person typed are barred and always valid.
const CUSTOM_VALIDITY = new WeakMap();
const BARRED_TYPES = new Set(["hidden", "button", "reset", "submit", "image"]);
function willValidate(el) {
  if (el.disabled || el.hasAttribute("disabled") || el.closest("fieldset[disabled]")) return false;
  if (el.tagName === "BUTTON") return (el.getAttribute("type") ?? "submit").toLowerCase() === "submit";
  if (el.tagName === "INPUT" && BARRED_TYPES.has((el.getAttribute("type") ?? "text").toLowerCase())) return false;
  if ((el.tagName === "INPUT" || el.tagName === "TEXTAREA") && el.hasAttribute("readonly")) return false;
  return true;
}
function validityOf(el) {
  const flags = { valueMissing: false, typeMismatch: false, patternMismatch: false, tooLong: false, tooShort: false, rangeUnderflow: false, rangeOverflow: false, stepMismatch: false, badInput: false, customError: Boolean(CUSTOM_VALIDITY.get(el)) };
  if (willValidate(el) && el.tagName !== "BUTTON") {
    const type = (el.getAttribute("type") ?? "text").toLowerCase();
    const value = String(el.value ?? "");
    if (el.hasAttribute("required")) {
      if (type === "checkbox") flags.valueMissing = !el.checked;
      else if (type === "radio") {
        const name = el.getAttribute("name");
        const scope = el.form ?? el.ownerDocument;
        flags.valueMissing = !(name ? [...scope.querySelectorAll(`input[type=radio][name="${name}"]`)] : [el]).some((radio) => radio.checked);
      } else flags.valueMissing = value === "";
    }
    if (value !== "") {
      if (type === "email") flags.typeMismatch = !value.split(el.hasAttribute("multiple") ? "," : "\u0000").every((one) => /^[^\s@]+@[^\s@]+$/.test(one.trim()));
      if (type === "url") {
        try {
          new URL(value);
        } catch {
          flags.typeMismatch = true;
        }
      }
      const pattern = el.getAttribute("pattern");
      if (pattern !== null && el.tagName === "INPUT") {
        for (const regexFlags of ["v", "u"]) {
          try {
            flags.patternMismatch = !new RegExp(`^(?:${pattern})$`, regexFlags).test(value);
            break;
          } catch {}
        }
      }
      if (type === "number" || type === "range") {
        const n = Number(value);
        if (Number.isNaN(n)) flags.badInput = true;
        else {
          const min = el.getAttribute("min");
          const max = el.getAttribute("max");
          if (min !== null && min !== "" && n < Number(min)) flags.rangeUnderflow = true;
          if (max !== null && max !== "" && n > Number(max)) flags.rangeOverflow = true;
        }
      }
    }
  }
  return { ...flags, valid: !Object.values(flags).some(Boolean) };
}
function validationMessageOf(el) {
  const validity = validityOf(el);
  if (validity.customError) return CUSTOM_VALIDITY.get(el);
  if (validity.valueMissing) return "Please fill out this field.";
  if (validity.typeMismatch) return "Please enter a valid value.";
  if (validity.patternMismatch) return "Please match the requested format.";
  if (validity.rangeUnderflow || validity.rangeOverflow) return "Please enter a value in range.";
  if (validity.badInput) return "Please enter a number.";
  return "";
}
function checkControl(el) {
  const valid = INTERNALS.has(el) ? INTERNALS.get(el).validity.valid : !willValidate(el) || validityOf(el).valid;
  if (!valid) el.dispatchEvent(new Event("invalid", { cancelable: true }));
  return valid;
}
for (const name of ["HTMLButtonElement", "HTMLInputElement", "HTMLSelectElement", "HTMLTextAreaElement"]) {
  const Ctor = globalThis[name];
  if (!Ctor || "setCustomValidity" in Ctor.prototype) continue;
  Object.defineProperties(Ctor.prototype, {
    willValidate: { configurable: true, get() { return willValidate(this); } },
    validity: { configurable: true, get() { return validityOf(this); } },
    validationMessage: { configurable: true, get() { return willValidate(this) ? validationMessageOf(this) : ""; } },
    setCustomValidity: { configurable: true, writable: true, value(message) { CUSTOM_VALIDITY.set(this, String(message ?? "")); } },
    checkValidity: { configurable: true, writable: true, value() { return checkControl(this); } },
    reportValidity: { configurable: true, writable: true, value() { return checkControl(this); } },
  });
}
/** Each control a form holds or names with its `form` attribute, form-associated custom elements among them, in tree order. */
function controlsOf(form) {
  const named = form.id ? [...form.ownerDocument.querySelectorAll(`[form="${form.id}"]`)] : [];
  return [...form.querySelectorAll("*"), ...named].filter((el) => ["INPUT", "SELECT", "TEXTAREA", "BUTTON"].includes(el.tagName) || INTERNALS.has(el));
}
for (const method of ["checkValidity", "reportValidity"]) {
  if (typeof globalThis.HTMLElement.prototype[method] === "function") continue;
  globalThis.HTMLElement.prototype[method] = function () {
    if (this.tagName !== "FORM") return true;
    let valid = true;
    for (const control of controlsOf(this)) valid = checkControl(control) && valid;
    return valid;
  };
}
// linkedom's form has no `requestSubmit`. A browser's validates the form
// unless the form or the submitter turns validation off, then fires a
// cancelable `submit` naming the submitter.
if (typeof globalThis.HTMLElement.prototype.requestSubmit !== "function") {
  globalThis.HTMLElement.prototype.requestSubmit = function (submitter) {
    if (this.tagName !== "FORM") throw new TypeError("requestSubmit is a form's");
    const validates = !this.hasAttribute("novalidate") && !submitter?.hasAttribute?.("formnovalidate");
    if (validates && !this.reportValidity()) return;
    const event = new Event("submit", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "submitter", { value: submitter ?? null, configurable: true });
    this.dispatchEvent(event);
  };
}
// A form handler that clears its own fields after keeping them is ordinary,
// and linkedom has no `reset`. Each control goes back to the default the
// markup gave it, which is what a browser does.
if (typeof globalThis.HTMLElement.prototype.reset !== "function") {
  globalThis.HTMLElement.prototype.reset = function () {
    if (this.tagName !== "FORM") return;
    for (const el of this.querySelectorAll("input, textarea, select")) {
      const type = (el.getAttribute("type") || "").toLowerCase();
      if (type === "checkbox" || type === "radio") {
        el.checked = el.hasAttribute("checked");
        continue;
      }
      if (el.tagName === "SELECT") {
        for (const option of el.querySelectorAll("option")) option.selected = option.hasAttribute("selected");
        continue;
      }
      el.value = el.getAttribute(el.tagName === "TEXTAREA" ? "value" : "value") ?? el.textContent ?? "";
    }
    this.dispatchEvent(new Event("reset", { bubbles: true, cancelable: true }));
  };
}
if (typeof globalThis.DOMParser === "function") {
  const parse = globalThis.DOMParser.prototype.parseFromString;
  globalThis.DOMParser.prototype.parseFromString = function (source, mime) {
    const text = String(source);
    const whole = mime !== "text/html" || /^\s*(<!doctype|<html)/i.test(text);
    const parsed = parse.call(this, whole ? text : `<!doctype html><html><head></head><body>${text}</body></html>`, mime);
    oneText(parsed);
    return parsed;
  };
}
