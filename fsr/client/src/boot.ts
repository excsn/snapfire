import { enableEmbeds } from "./embed.js";
import { adoptCatalog, adoptLocale } from "./locale.js";
import { loadDeclaredScripts, loadMarkedScript } from "./script.js";
import { settlePlaced, unplaced } from "./places.js";
import { enablePwa } from "./pwa.js";
import { CHILDREN_ATTR, MARKUP_ATTR, REGION_KEY, SSR_ATTR } from "./render.js";
import { holdCalls } from "./replay.js";
import { endServer, isServerIsland, mountServer, patchServer, pauseServer, resumeServer } from "./server.js";
import { adopt, isPending, whenSettled } from "./store.js";
import { decodeValue, isRef, SfValue } from "./values.js";

export type Props = { [key: string]: SfValue };
/** Mounts an island at `el`. `children` is what the server placed as the island's children, read once by boot, null when it placed none: an adapter renders them in its own tree, the islands among them of its own framework included. */
export type Mounter = (module: unknown, props: Props, el: Element, hydrate: boolean, children: Piece[] | null) => unknown;
/** Re-renders a mounted island in place with new props; `handle` is what the mounter returned. */
export type Patcher = (handle: unknown, module: unknown, props: Props, el: Element) => void;
/** Ends a mounted island, running whatever its framework runs when a root goes away; `handle` is what the mounter returned. */
export type Unmounter = (handle: unknown, el: Element) => void;
/** With `paused` true, hides a mounted island in place while its DOM is out of the document, its state kept and its effects stopped. With `paused` false, shows it again, returning a promise that settles once the island is shown when the framework shows it later. False when the framework cannot pause, which leaves the caller to end the island instead. */
export type Pauser = (handle: unknown, el: Element, paused: boolean) => boolean | Promise<void>;

export type MountTiming = "load" | "visible" | "idle";

/** One node of an island's children as the server wrote them. */
export type Piece = TextPiece | CommentPiece | ElementPiece | IslandPiece;

export interface TextPiece {
  kind: "text";
  text: string;
}

export interface CommentPiece {
  kind: "comment";
  text: string;
}

export interface ElementPiece {
  kind: "element";
  /** The element as the server wrote it, for an adapter to take over whole when no island of its framework is under it. */
  node: Element;
  tag: string;
  attrs: { [name: string]: string };
  children: Piece[];
}

export interface IslandPiece {
  kind: "island";
  /** The marker as the server wrote it, holding the island's markup. */
  marker: Element;
  /** The props script after the marker, which the piece takes in with it. */
  script: Element | null;
  moduleId: string;
  /** The registry's entry for the module, undefined while no registry has named it. */
  entry: IslandEntry | undefined;
  props: Props;
  /** The props as the server encoded them. */
  encoded: unknown;
  when: MountTiming;
  /** Whether the server rendered the island's own markup. */
  ssr: boolean;
  /** The island's own children, null when the server placed none. */
  children: Piece[] | null;
}

export interface IslandEntry {
  loader: () => Promise<unknown>;
  mount: Mounter;
  /** When hydration happens: immediately, when scrolled into view or when the main thread is idle. Defaults to "load". Per island, not per page. */
  when?: MountTiming;
  patch?: Patcher;
  /** Called by `discard` for an island whose marker is leaving the document. Left out, the root is dropped as it stands. */
  unmount?: Unmounter;
  /** Called by `release` for an island whose page activity holds and by `resume` when the page comes back. Left out, `release` ends the island. */
  pause?: Pauser;
}

interface Mounted {
  entry: IslandEntry;
  moduleId: string;
  handle: Promise<unknown>;
  /** What the mounter returned, once it has; undefined while the loader is in flight or after a failed mount. */
  root: unknown;
  /** Set by `discard`. A loader that resolves after it mounts nothing. */
  gone: boolean;
  /** The props the island last mounted or patched with. */
  props: Props;
  /** What the payload behind the last patch said about the regions inside this island, for the adapter to hand its nested islands. */
  regions: unknown;
  /** The markup the payload behind the last patch gave the island's children region, null when it gave none. */
  children: string | null;
  /** The markup the payload behind the last patch gave the island's markup prop regions, by region number. */
  markup: { [n: string]: string } | null;
}

const mounted = new WeakMap<Element, Mounted>();

/** Islands `release` paused, which `resume` shows again. */
const paused = new WeakSet<Element>();

/** How to call off a mount whose timing has not fired, by marker. */
const pending = new WeakMap<Element, () => void>();

const islands = new Map<string, IslandEntry>();

export function registerIsland(moduleId: string, entry: IslandEntry): void {
  deferred.delete(moduleId);
  islands.set(moduleId, entry);
}

/** What an island mounts with: an adapter's mounter and the hooks beside it. */
export interface Adapter {
  mount: Mounter;
  patch?: Patcher;
  unmount?: Unmounter;
  pause?: Pauser;
}

/** An island registered before its adapter is loaded. `adapter` is imported when a scan first finds an island naming it, once for every island that names the same loader, so a page holding none of its islands loads no framework. */
export interface DeferredIsland {
  loader: () => Promise<unknown>;
  adapter: () => Promise<Adapter>;
  when?: MountTiming;
}

const deferred = new Map<string, DeferredIsland>();
/** Adapter loaders whose import is in flight. */
const adapting = new Set<() => Promise<Adapter>>();
/** What each adapter loader answered once it landed. */
const adapted = new Map<() => Promise<Adapter>, Adapter>();

/** Registers an island whose adapter loads when the island is first found, replacing what was registered under `moduleId` as `registerIsland` does. An adapter already loaded is used at once. */
export function registerDeferredIsland(moduleId: string, island: DeferredIsland): void {
  const adapter = adapted.get(island.adapter);
  if (adapter) {
    deferred.delete(moduleId);
    islands.set(moduleId, { loader: island.loader, when: island.when, ...adapter });
    return;
  }
  islands.delete(moduleId);
  deferred.set(moduleId, island);
}

/** Starts the import of the adapter `moduleId` was deferred with and scans again once every island naming it is registered with its hooks. False when no registry deferred the island. A miss is not reported while the import is in flight. */
function adapt(moduleId: string): boolean {
  const island = deferred.get(moduleId);
  if (!island) return false;
  const load = island.adapter;
  if (adapting.has(load)) return true;
  adapting.add(load);
  loading += 1;
  load()
    .then((adapter) => {
      adapted.set(load, adapter);
      for (const [id, waiting] of Array.from(deferred)) {
        if (waiting.adapter !== load) continue;
        deferred.delete(id);
        islands.set(id, { loader: waiting.loader, when: waiting.when, ...adapter });
      }
      scan(document);
    })
    .catch((err) => console.warn(`sf: loading the adapter for ${moduleId} failed`, err))
    .finally(() => {
      adapting.delete(load);
      loading -= 1;
      report();
    });
  return true;
}

const modules = new Map<string, () => Promise<unknown>>();

/** Registers a module the browser imports a function prop from, by the file's path as the build names it, so a module reference `file#export` among an island's props resolves to that export before the island mounts. */
export function registerModule(file: string, loader: () => Promise<unknown>): void {
  modules.set(file, loader);
}

/** `props` with every module reference, `file#export`, replaced by the export it names, imported through the module's registered loader; a reference to a module no registry knew stays as it is and is warned about once. */
async function resolveModuleRefs(props: Props): Promise<Props> {
  const refs: { id: string; set: (value: SfValue) => void }[] = [];
  const walk = (value: SfValue, set: (value: SfValue) => void): void => {
    if (isRef(value)) {
      if (value.kind === "module") refs.push({ id: value.id, set });
      return;
    }
    if (Array.isArray(value)) {
      value.forEach((item, i) => walk(item, (v) => ((value as SfValue[])[i] = v)));
      return;
    }
    if (value && typeof value === "object" && Object.getPrototypeOf(value) === Object.prototype) {
      const record = value as { [key: string]: SfValue };
      for (const key of Object.keys(record)) walk(record[key], (v) => (record[key] = v));
    }
  };
  for (const key of Object.keys(props)) walk(props[key], (v) => (props[key] = v));
  if (refs.length === 0) return props;
  await Promise.all(
    refs.map(async ({ id, set }) => {
      const at = id.lastIndexOf("#");
      const file = at < 0 ? id : id.slice(0, at);
      const name = at < 0 ? "default" : id.slice(at + 1);
      const loader = modules.get(file);
      if (!loader) {
        console.warn(`sf: no module registered for ${file}`);
        return;
      }
      const mod = (await loader()) as { [key: string]: SfValue };
      set(mod[name]);
    }),
  );
  return props;
}

/** Every island registered so far, by module id. */
export function registeredIslands(): ReadonlyMap<string, IslandEntry> {
  return islands;
}

/** The islands registered with an adapter that no scan has loaded yet. */
export function deferredIslands(): ReadonlyMap<string, DeferredIsland> {
  return deferred;
}

/** The props key an island's hoisted values ride under, among them the `Intl` calls the server answered. */
const HOISTED = "$h";

function rawPropsFor(root: ParentNode, id: string): unknown {
  const script = root.querySelector(`script[data-sf-props="${id}"]`) ?? document.querySelector(`script[data-sf-props="${id}"]`);
  if (!script || !script.textContent) return {};
  return JSON.parse(script.textContent);
}

function propsFor(root: ParentNode, id: string): Props {
  const props = decodeValue(rawPropsFor(root, id)) as Props;
  holdCalls(props[HOISTED]);
  return props;
}

/** An island marker's props script beside it and the props it holds, decoded and as written. */
export function markerProps(marker: Element): { script: Element | null; props: Props; encoded: unknown } {
  const next = marker.nextElementSibling;
  const script = next?.tagName === "SCRIPT" && next.getAttribute("data-sf-props") === marker.id ? next : null;
  const encoded = script?.textContent ? JSON.parse(script.textContent) : {};
  const props = decodeValue(encoded) as Props;
  holdCalls(props[HOISTED]);
  return { script, props, encoded };
}

/** Mounters whose adapter renders an island of its own kind nested in one it mounts inside that island's tree, with what says which of those islands it takes when it does not take them all. */
const nesting = new WeakMap<Mounter, ((el: Element) => boolean) | null>();

/** Says that `mount`'s adapter renders the children of an island it mounts in one tree with that island: every island of its own kind under it, else those `takes` answers true for. A scan then leaves those islands to it and mounts the rest as roots of their own. */
export function rendersNested(mount: Mounter, takes?: (el: Element) => boolean): void {
  nesting.set(mount, takes ?? null);
}

/** Whether the adapter of the island `outer` renders the island `inner` in its own tree. */
export function nestsIn(outer: IslandEntry | undefined, inner: IslandEntry | undefined): boolean {
  return outer !== undefined && inner !== undefined && outer.mount === inner.mount && nesting.has(outer.mount);
}

/** Whether `at` starts markup an island around it does not render: another island's marker, a segment region or a named slot region, the last two filled by the navigator. An island region, a children region and a markup prop region are the island's own. */
function startsOther(at: Element): boolean {
  if (at.tagName === "SF-I") return true;
  return at.tagName === "SF-S" && !at.hasAttribute("data-sf-island") && !at.hasAttribute(CHILDREN_ATTR) && !at.hasAttribute(MARKUP_ATTR);
}

/** Whether `node` is in the markup the island at `root` renders: nothing between them starts markup of another island or of a segment. */
export function owns(root: Element, node: Node): boolean {
  for (let at = node.parentElement; at; at = at.parentElement) {
    if (at === root) return true;
    if (startsOther(at)) return false;
  }
  return false;
}

/** The elements matching `selector` in the markup the island at `root` renders, in document order. */
export function owned(root: Element, selector: string): Element[] {
  return Array.from(root.querySelectorAll(selector)).filter((found) => owns(root, found));
}

/** The region holding `el`'s children: the `<sf-s data-sf-children>` its markup placed them in, else the inert `<template data-sf-children>` the server writes after its markup when its render did not place them. */
export function childrenRegion(el: Element): Element | null {
  return owned(el, `sf-s[${CHILDREN_ATTR}], template[${CHILDREN_ATTR}]`)[0] ?? null;
}

/** Moves what the server wrote inside `from` into `to`, the element a framework made in its place, so a listener or anything else bound to those nodes before the mount stays bound. Nothing moves when `to` is `from`, as it is while hydrating. Nothing moves either when `from` holds nothing any more. A template gives its content. */
export function adoptNodes(to: Element, from: ParentNode | null): void {
  if (from === null || to === from) return;
  const source = from instanceof HTMLTemplateElement ? from.content : from;
  if (source.firstChild === null) return;
  to.replaceChildren(...Array.from(source.childNodes));
}

/** `el`'s children as pieces, null when the server placed none. */
export function islandChildren(el: Element): Piece[] | null {
  const region = childrenRegion(el);
  if (!region) return null;
  return readPieces(region instanceof HTMLTemplateElement ? region.content.childNodes : region.childNodes);
}

/** Children markup a patch carries, as pieces. */
export function piecesOf(html: string): Piece[] {
  const template = document.createElement("template");
  template.innerHTML = html;
  return readPieces(template.content.childNodes);
}

/** The timing a marker's own placement asks for: the `data-sf-when` of the region around it, when that region is inside the island above it, else the registry's. */
function timingOf(marker: Element, entry: IslandEntry | undefined): MountTiming {
  const around = marker.parentElement?.closest("sf-s[data-sf-when], sf-i");
  const placed = around?.tagName === "SF-S" ? (around.getAttribute("data-sf-when") as MountTiming | null) : null;
  return placed ?? entry?.when ?? "load";
}

export function readPieces(nodes: ArrayLike<Node>): Piece[] {
  const out: Piece[] = [];
  const list = Array.from(nodes);
  for (let i = 0; i < list.length; i++) {
    const node = list[i];
    if (node.nodeType === 3) {
      out.push({ kind: "text", text: node.textContent ?? "" });
      continue;
    }
    if (node.nodeType === 8) {
      out.push({ kind: "comment", text: (node as Comment).data });
      continue;
    }
    if (!(node instanceof Element)) continue;
    const moduleId = node.tagName === "SF-I" ? node.getAttribute("data-sf-module") : null;
    if (moduleId === null) {
      const attrs: { [name: string]: string } = {};
      for (const attr of Array.from(node.attributes)) attrs[attr.name] = attr.value;
      const inner = node instanceof HTMLTemplateElement ? node.content.childNodes : node.childNodes;
      out.push({ kind: "element", node, tag: node.tagName.toLowerCase(), attrs, children: readPieces(inner) });
      continue;
    }
    const { script, props, encoded } = markerProps(node);
    if (script && list[i + 1] === script) i++;
    const entry = islands.get(moduleId);
    out.push({ kind: "island", marker: node, script, moduleId, entry, props, encoded, when: timingOf(node, entry), ssr: serverRendered(node), children: islandChildren(node) });
  }
  return out;
}

/** Each module an island nested in `el` and rendered in its tree needs before that tree first renders: those its own placement times on load, under `el` or among `children`. What arrives is held for `loadedModule`, so the tree never waits on one. Module references in the props of the islands among `children` are resolved in place. */
function prepareNested(entry: IslandEntry, el: Element, children: Piece[] | null): Promise<unknown> {
  const work: Promise<unknown>[] = [];
  const need = (inner: IslandEntry | undefined, when: MountTiming) => {
    if (inner && nestsIn(entry, inner) && when === "load" && !loaded.has(inner)) work.push(inner.loader().then((mod) => void loaded.set(inner, mod)));
  };
  for (const marker of Array.from(el.querySelectorAll("sf-i"))) {
    const inner = islands.get(marker.getAttribute("data-sf-module") ?? "");
    need(inner, timingOf(marker, inner));
  }
  const walk = (pieces: Piece[]) => {
    for (const piece of pieces) {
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

/** The modules of nested islands loaded so far, by registry entry. */
const loaded = new WeakMap<IslandEntry, unknown>();

/** The module an entry names, once something has loaded it, else undefined. */
export function loadedModule(entry: IslandEntry): unknown {
  return loaded.get(entry);
}

/** Loads the module an entry names and holds it for `loadedModule`. */
export function loadModule(entry: IslandEntry): Promise<unknown> {
  return entry.loader().then((mod) => {
    loaded.set(entry, mod);
    return mod;
  });
}

/** `html` without the marks a scan and a mount leave on the markers in it, so a copy of live markup is mounted afresh by the next scan. */
export function unmarked(html: string): string {
  if (!html.includes(SCHEDULED)) return html;
  const template = document.createElement("template");
  template.innerHTML = html;
  for (const marker of Array.from(template.content.querySelectorAll(`sf-i[${SCHEDULED}]`))) {
    marker.removeAttribute(SCHEDULED);
    marker.removeAttribute(MOUNTED);
  }
  return template.innerHTML;
}

/** Marks an island an adapter rendered in the tree of the one around it as taken and mounted, as a scan and a mount mark one of their own. */
export function markRendered(el: Element): void {
  el.setAttribute(SCHEDULED, "");
  el.setAttribute(MOUNTED, "");
}

/** Whether the island above `el` renders it in its own tree, which leaves it to that island's adapter: an island of the same framework placed in its body, among its children or in a markup prop. One in a layout's segment or named slot is a root of its own. Undecided while no registry has named the island above. */
function inParentTree(el: Element, entry: IslandEntry | undefined): boolean | null {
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

/** The mounter for an island whose module defines a custom element: importing the module is the whole mount, since the element the server already wrote upgrades itself once its definition runs. What the island's timing schedules, then, is the import. */
export const defineMounter: Mounter = () => undefined;

/** Reports that the island at `el` did not hydrate to the markup the server wrote, as an error naming its module. A mounter calls it for each mismatch its framework finds, since a framework may report only the first one on a page. */
export function hydrationMismatch(el: Element, detail?: unknown): void {
  const module = el.closest("sf-i")?.getAttribute("data-sf-module") ?? "an island";
  console.error(`sf: ${module} did not hydrate to the server's markup`, ...(detail === undefined ? [] : [detail]));
}

/** Whether the server rendered this island's own markup, which is what decides hydrating over mounting. */
export function serverRendered(el: Element): boolean {
  return el.hasAttribute(SSR_ATTR);
}

/** An island the nearest island above it has not rendered and has not yet mounted. That mount takes this element out of the document and puts it back only where its render places the region holding it, so nothing mounts here first. The parent's own mount reaches it instead, once that mount has run: a parent that renders nothing but its regions still holds no markup of its own then. */
function awaitingAnAncestor(el: Element): boolean {
  const above = el.parentElement?.closest("sf-i");
  return above !== null && above !== undefined && !serverRendered(above) && !above.hasAttribute(MOUNTED);
}

/** The mount before the next one, so islands mount in the order they were scheduled, document order for a scan, whatever order their modules land in. A framework's module state then advances across a page's islands in the order the server rendered them, as it does across the components of one app. Modules still load in parallel. */
let lastMount: Promise<unknown> = Promise.resolve();

/** Islands `remount` asked to mount afresh rather than hydrate the markup they hold. */
const fresh = new WeakSet<Element>();

/** Hears each island mount: its module, whether it failed and the milliseconds from the moment it was due to mount until it mounted. The time includes waiting behind earlier islands. */
export type MountListener = (moduleId: string, ms: number, failed: boolean) => void;

const mountListeners = new Set<MountListener>();

/** Calls `listener` after every island mount from now on. Returns what stops it. */
export function onIslandMount(listener: MountListener): () => void {
  mountListeners.add(listener);
  return () => mountListeners.delete(listener);
}

function heardMount(moduleId: string, started: number, failed: boolean): void {
  if (mountListeners.size === 0) return;
  const ms = performance.now() - started;
  mountListeners.forEach((listener) => listener(moduleId, ms, failed));
}

function mountNow(entry: IslandEntry, moduleId: string, el: Element, props: Props): void {
  const started = performance.now();
  const hydrate = !fresh.has(el) && serverRendered(el);
  fresh.delete(el);
  const island: Mounted = { entry, moduleId, handle: Promise.resolve(undefined), root: undefined, gone: false, props, regions: null, children: null, markup: null };
  const children = islandChildren(el);
  const ready = Promise.all([entry.loader(), resolveModuleRefs(props), prepareNested(entry, el, children)]);
  const turn = lastMount.then(() => ready);
  island.handle = turn
    .then(([mod, resolved]) => {
      island.props = resolved;
      return island.gone ? undefined : entry.mount(mod, resolved, el, hydrate, children);
    })
    .then((value) => {
      if (island.gone) return undefined;
      island.root = value;
      el.setAttribute(MOUNTED, "");
      heardMount(moduleId, started, false);
      return value;
    })
    .catch((err) => {
      console.warn(`sf: mounting ${moduleId} failed`, err);
      heardMount(moduleId, started, true);
      return undefined;
    });
  lastMount = island.handle;
  mounted.set(el, island);
}

/** Ends every island under `root`, `root` itself included when it is a marker, before the caller takes those nodes out of the document: a mount still waiting on its timing is called off, one whose loader is in flight mounts nothing when it lands and a mounted one is handed to its entry's `unmount`, nested islands before the island around them. What was mounted there is forgotten, so `islandState` answers null and `patchIsland` false. Call it on every node removed by anything other than a mounted root's own render, since a root left in a detached element keeps running: its effects never clean up and whatever they hold stays held. */
export function discard(root: ParentNode): void {
  const markers = Array.from(root.querySelectorAll("sf-i"));
  if (root instanceof Element && root.tagName === "SF-I") markers.unshift(root);
  for (const el of markers.reverse()) {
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

/** Readies every island under `root` for a stay outside the document that may end with the nodes put back. A mounted island whose entry pauses is paused and kept. So is a server island, which runs nothing in the browser. Any other island whose entry has an `unmount` is ended as `discard` ends it and its marker unmarked, so a later morph replaces it and a scan mounts it afresh; a mount still waiting on its timing the same. An island with no `unmount`, a custom element's, stays as it is: the browser disconnects the element and connects it again when the nodes come back. */
export function release(root: ParentNode): void {
  const markers = Array.from(root.querySelectorAll("sf-i"));
  if (root instanceof Element && root.tagName === "SF-I") markers.unshift(root);
  for (const el of markers.reverse()) {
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

/** Shows again every island under `root` that `release` paused, now that its nodes are back in the document. Settles once each adapter that says when has shown its island. */
export function resume(root: ParentNode): Promise<void> {
  const markers = Array.from(root.querySelectorAll("sf-i"));
  if (root instanceof Element && root.tagName === "SF-I") markers.unshift(root);
  const shown: Promise<void>[] = [];
  for (const el of markers) {
    if (!paused.delete(el)) continue;
    if (isServerIsland(el)) {
      resumeServer(el);
      continue;
    }
    const island = mounted.get(el);
    const showing = island && island.root !== undefined ? island.entry.pause?.(island.root, el, false) : undefined;
    if (showing instanceof Promise) shown.push(showing);
  }
  return Promise.all(shown).then(() => {});
}

/** The props an island last took, the regions the last payload described inside it and the markup it gave the island's children, for an adapter placing its nested islands and its children. Null when nothing is mounted at `el`. */
export function islandState(el: Element): { props: Props; regions: unknown; children: string | null; markup: { [n: string]: string } | null } | null {
  const island = mounted.get(el);
  return island ? { props: island.props, regions: island.regions, children: island.children, markup: island.markup } : null;
}

/** Re-renders the island mounted at `el` with `props`, in place, keeping its DOM and its state. `regions` is what the payload behind this patch says about the islands inside it and `children` the markup it gives the island's children region, both read back by the adapter through `islandState`. `encoded` is `props` as the server encoded them, which a server island hands back in place of encoding `props` again. False when nothing is mounted there or the island's entry has no patcher. */
export async function patchIsland(el: Element, props: Props, regions: unknown = null, children: string | null = null, encoded?: unknown, markup: { [n: string]: string } | null = null): Promise<boolean> {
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

/** How a marker a navigation keeps takes the new markup. `patched` hands a running island its props. `morphed` applies the server's change, since nothing mounted over a definition's markup and that markup stays the server's. `replaced` puts the new marker in, since an island with no patcher cannot take props and one whose timing has not fired holds the old ones and no state worth keeping. */
export function keptBy(el: Element): "patched" | "morphed" | "replaced" {
  if (islands.get(el.getAttribute("data-sf-module") ?? "")?.mount === defineMounter) return "morphed";
  return isServerIsland(el) || mounted.get(el)?.entry.patch ? "patched" : "replaced";
}

function schedule(entry: IslandEntry, moduleId: string, el: Element, props: Props): void {
  switch (entry.when ?? "load") {
    case "load":
      mountNow(entry, moduleId, el, props);
      return;
    case "visible": {
      const observer = new IntersectionObserver((entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          observer.disconnect();
          pending.delete(el);
          mountNow(entry, moduleId, el, props);
        }
      });
      pending.set(el, () => observer.disconnect());
      observer.observe(el);
      return;
    }
    case "idle": {
      let off = false;
      const run = () => {
        pending.delete(el);
        if (!off) mountNow(entry, moduleId, el, props);
      };
      pending.set(el, () => {
        off = true;
      });
      const idle = (window as { requestIdleCallback?: (cb: () => void) => void }).requestIdleCallback;
      if (idle) {
        idle(run);
      } else {
        setTimeout(run, 1);
      }
      return;
    }
  }
}

/** Settles when an island's timing fires: at once on load, once its element is in view or once the main thread is idle. */
export function timingFired(when: MountTiming, find: () => Element | null): Promise<void> {
  if (when === "load") return Promise.resolve();
  if (when === "idle") return new Promise((resolve) => ((globalThis as { requestIdleCallback?: (cb: () => void) => void }).requestIdleCallback ?? setTimeout)(() => resolve()));
  return new Promise((resolve) => {
    const observe = (el: Element | null) => {
      if (!el || typeof IntersectionObserver === "undefined") return resolve();
      const observer = new IntersectionObserver((entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          observer.disconnect();
          resolve();
        }
      });
      observer.observe(el);
    };
    const now = find();
    if (now) observe(now);
    else setTimeout(() => observe(find()));
  });
}

/** Marks a marker some scan has taken, so a rescan leaves it alone however its timing is still waiting. What it does not say is that anything mounted: [`MOUNTED`] says that. */
const SCHEDULED = "data-sf-scheduled";

/** Marks a marker whose mounter has run. A `visible` or `idle` island carries [`SCHEDULED`] from the scan that took it and this one only once its timing fired, which is the difference a test reads. */
const MOUNTED = "data-sf-mounted";

/** The name placed content gives the island that placed it: its region key, else its id. */
function islandName(el: Element, props: Props): string {
  const key = props[REGION_KEY];
  return typeof key === "string" ? key : el.id;
}

/** Whether the island named `name`, by its region key or else its id, is mounted in the document. */
export function mountedIsland(name: string): boolean {
  return Array.from(document.querySelectorAll(`sf-i[${MOUNTED}]`)).some((el) => el.id === name || markerProps(el).props[REGION_KEY] === name);
}

/** Ends the island named `name` (its region key or else its id) and mounts it again afresh. */
export function remount(name: string): void {
  for (const el of Array.from(document.querySelectorAll("sf-i"))) {
    if (el.id !== name && markerProps(el).props[REGION_KEY] !== name) continue;
    discard(el);
    el.removeAttribute(SCHEDULED);
    el.removeAttribute(MOUNTED);
    fresh.add(el);
    if (el.parentNode) scan(el.parentNode);
    return;
  }
}

/** Mounts every unmounted island marker under `root`, honoring each island's timing: the `data-sf-when` of the region a page or layout placed it in, else the registry's. An island with placed content whose place has not arrived waits while a streamed slot is still pending, which is the only way the place can still come. Once nothing can bring it, the content is dropped and the island mounts afresh, since a framework cannot hydrate content it finds nowhere. Idempotent. */
export function scan(root: ParentNode): void {
  settlePlaced();
  const orphans = unplaced();
  const streaming = document.querySelector("[data-sf-slot]") !== null;
  for (const el of Array.from(root.querySelectorAll(`sf-i:not([${SCHEDULED}])`))) {
    const moduleId = el.getAttribute("data-sf-module");
    if (!moduleId) continue;
    if (awaitingAnAncestor(el)) continue;
    if (inParentTree(el, islands.get(moduleId)) !== false) continue;
    if (el.parentElement?.closest("sf-s[data-sf-mode]")?.getAttribute("data-sf-mode") === "server") {
      el.setAttribute(SCHEDULED, "");
      const raw = { ...((rawPropsFor(root, el.id) ?? {}) as { [key: string]: unknown }) };
      const keys = awaited(decodeValue((raw[AWAITS] ?? null) as SfValue));
      delete raw[AWAITS];
      afterSettled(el, keys, () => {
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
      for (const piece of runs) for (const n of piece.nodes) n.remove();
      fresh.add(el);
    }
    el.setAttribute(SCHEDULED, "");
    const placed = el.parentElement?.closest("sf-s[data-sf-when]")?.getAttribute("data-sf-when") as MountTiming | null;
    const keys = awaited(props[AWAITS]);
    delete props[AWAITS];
    afterSettled(el, keys, () => schedule(placed ? { ...entry, when: placed } : entry, moduleId, el, props));
  }
}

/** The props key the server writes on an island it held: the store keys it read that a deferred segment had yet to seed. */
const AWAITS = "$aw";

function awaited(value: unknown): string[] {
  return Array.isArray(value) ? value.map(String) : [];
}

/** Runs `then` once none of `keys` is pending, at once when none is. The server held this island's markup until those seeds land, so mounting it before would show a value about to be replaced. `discard` calls the wait off. */
function afterSettled(el: Element, keys: string[], then: () => void): void {
  if (!keys.some(isPending)) {
    then();
    return;
  }
  let off = false;
  pending.set(el, () => {
    off = true;
  });
  void whenSettled(keys).then(() => {
    if (off) return;
    pending.delete(el);
    then();
  });
}

/** Module ids no registry knew when a scan reached them. A miss is not yet a defect: a mounted site registers its islands when its own entry module runs, which is after the shell's `boot` has already scanned the document. */
const missing = new Set<string>();
/** Entry modules already imported, so a site's islands register once however many payloads name them. */
const entries = new Set<string>();
let loading = 0;
let armed = false;
/** Whether `DOMContentLoaded` or `load` has fired since this module ran. */
let contentLoaded = false;

/** Whether every entry module the document names has run. Module scripts are deferred, so they all execute before `DOMContentLoaded`, which has not fired while the state is `loading` or `interactive`. */
function entriesRan(): boolean {
  return contentLoaded || document.readyState === "complete";
}

/** Warns of each miss no registry knows, once no import that could register it is in flight and every entry module in the document has run. */
function report(): void {
  if (loading > 0 || !entriesRan()) return;
  for (const moduleId of missing) {
    if (!islands.has(moduleId) && !deferred.has(moduleId)) console.warn(`sf: no island registered for ${moduleId}`);
  }
  missing.clear();
}

/** Settles the misses once every entry module in the document has run. */
function arm(): void {
  if (armed) return;
  armed = true;
  if (entriesRan()) {
    queueMicrotask(() => {
      armed = false;
      report();
    });
    return;
  }
  const run = () => {
    if (!armed) return;
    armed = false;
    contentLoaded = true;
    report();
  };
  document.addEventListener("DOMContentLoaded", run, { once: true });
  window.addEventListener("load", run, { once: true });
}

/** Imports an entry module once and rescans, so the islands it registers mount. Call it before the scan that will miss them, so a miss is not reported while its registration is in flight. */
export function loadEntry(src: string): void {
  if (entries.has(src)) return;
  entries.add(src);
  loading += 1;
  import(src)
    .then(() => scan(document))
    .catch((err) => {
      entries.delete(src);
      console.warn(`sf: loading ${src} failed`, err);
    })
    .finally(() => {
      loading -= 1;
      report();
    });
}

const filling = new WeakSet<Document>();

/** Scans the document and keeps scanning as streamed slots fill in. Calling it again scans again without listening twice. */
export function boot(): void {
  const g = globalThis as { __sf?: Record<string, unknown> };
  g.__sf = Object.assign(g.__sf ?? {}, { script: loadMarkedScript });
  const run = () => {
    scan(document);
    loadDeclaredScripts(document);
  };
  adopt();
  adoptLocale();
  adoptCatalog();
  enableEmbeds();
  enablePwa();
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", run, { once: true });
  } else {
    run();
  }
  if (!filling.has(document)) {
    filling.add(document);
    document.addEventListener("sf:fill", run);
  }
}

/** The mark a stylesheet the client owns carries, written by the server on a document and by `addStyles` on a navigation. A link without it belongs to the document and is never taken away. */
const CSS_MARK = "data-sf-css";

/** Brings the owned stylesheets to exactly `hrefs`: `addStyles`, then `pruneStyles` once the new ones are in. */
export function applyStyles(hrefs: string[], timeout = 2000): Promise<void> {
  return addStyles(hrefs, timeout).then(() => pruneStyles(hrefs));
}

/** Adds each of `hrefs` the document does not hold yet, after everything else so their rules still win. Resolves when the new ones have loaded or after `timeout` so a href that never answers cannot hold a navigation open. */
export function addStyles(hrefs: string[], timeout = 2000): Promise<void> {
  const head = document.head;
  const held = new Set(Array.from(head.querySelectorAll<HTMLLinkElement>(`link[${CSS_MARK}]`)).map((link) => link.href));
  const pending: Promise<void>[] = [];
  for (const href of hrefs) {
    if (held.has(new URL(href, location.href).href)) continue;
    const link = document.createElement("link");
    link.rel = "stylesheet";
    link.setAttribute(CSS_MARK, "");
    link.href = href;
    pending.push(
      new Promise<void>((done) => {
        const settle = () => done();
        link.addEventListener("load", settle, { once: true });
        link.addEventListener("error", settle, { once: true });
        setTimeout(settle, timeout);
      }),
    );
    head.appendChild(link);
  }
  return pending.length === 0 ? Promise.resolve() : Promise.all(pending).then(() => undefined);
}

/** Takes away each owned stylesheet `hrefs` does not name. A navigation runs it after the swap, so the page leaving keeps its styles for as long as it shows, a view transition's snapshot of it included. */
export function pruneStyles(hrefs: string[]): void {
  const wanted = new Set(hrefs.map((href) => new URL(href, location.href).href));
  for (const link of Array.from(document.head.querySelectorAll<HTMLLinkElement>(`link[${CSS_MARK}]`))) {
    if (!wanted.has(link.href)) link.remove();
  }
}
