import { loadMarkedScript } from "./script.js";
import { addStyles, discard, keptBy, loadEntry, mountedIsland, owned, patchIsland, pruneStyles, release, remount, resume, scan } from "./boot.js";
import { filledPlaces, placedPieces, recordFilled, type Piece } from "./places.js";
import { addCatalog, catalog, currentLocale, currentLocales, setLocale, type Catalog } from "./locale.js";
import { Head, HeadRow, linesOf, parseRow, Segment, SfNode } from "./reader.js";
import { CHILDREN_ATTR, childrenOf, escapeKey, markupOf, nodeToHtml, PLACED_ATTR, PLACED_END, PLACED_ISLAND, PLACED_OPEN, PLACED_TO, propsScript, regionSources, renderSegment, subtreeAt, IdAlloc } from "./render.js";
import { parsed, previousMarker, previousRegion, readyRecords, recordMarker, recordMorphed, recordWritten } from "./rendered.js";
import { morphElement, morphNodes, type MorphHooks } from "./server.js";
import { contribute, restore, retain, take, transaction, type Contribution } from "./store.js";
import type { SfValue } from "./values.js";

let current: Segment | null = null;
const ids: IdAlloc = { next: 0 };

interface Region {
  start: Comment;
  end: Comment;
}

/** A key is `module` or `module?params`, ending in `@locale` under a locale that is not the default one; the module half decides whether two segments are the same kind of thing. */
function moduleOf(key: string): string {
  const q = key.indexOf("?");
  const bare = q === -1 ? key : key.slice(0, q);
  const at = bare.lastIndexOf("@");
  return at !== -1 && currentLocales().includes(bare.slice(at + 1)) ? bare.slice(0, at) : bare;
}

/** Finds the comment pair delimiting a segment's region, respecting nesting. */
function findRegion(key: string): Region | null {
  const open = `sf-g:${escapeKey(key)}`;
  const walker = document.createTreeWalker(document.documentElement.parentNode ?? document, NodeFilter.SHOW_COMMENT);
  let start: Comment | null = null;
  let depth = 0;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = (node as Comment).data;
    if (!start) {
      if (text === open) start = node as Comment;
    } else if (text.startsWith("sf-g:")) {
      depth++;
    } else if (text === "/sf-g") {
      if (depth === 0) return { start, end: node as Comment };
      depth--;
    }
  }
  return null;
}

/** Ends the islands between a region's delimiters, before the nodes between them go. */
function discardRegion(region: Region): void {
  for (let n: Node | null = region.start.nextSibling; n && n !== region.end; n = n.nextSibling) {
    if (n instanceof Element) discard(n);
  }
}

/** Writes `html` into `el` the way the parser reads a document, declarative shadow roots included, where the browser has `setHTMLUnsafe`. Through `innerHTML` a `<template shadowrootmode>` stays a child, which the element's `shadowOf` answers. The placed content in it moves to the end of the body. What it wrote is recorded as the server's, before anything else can touch it. */
function writeMarkup(el: Element, html: string): void {
  const unsafe = (el as Element & { setHTMLUnsafe?: (html: string) => void }).setHTMLUnsafe;
  if (typeof unsafe === "function") unsafe.call(el, html);
  else el.innerHTML = html;
  const root = el instanceof HTMLTemplateElement ? el.content : el;
  liftPlaced(root);
  recordWritten(Array.from(root.childNodes));
}

function removePiece(piece: Piece): void {
  for (const n of piece.nodes) {
    if (n instanceof Element) discard(n);
    n.remove();
  }
}

/** Runs a navigation lifted for an island that was mounted when they arrived, with the runs that island placed before. Which pair survives is known once the diff has kept the island or replaced it. */
const contested: { fresh: Piece[]; old: Piece[]; island: string }[] = [];

/** Moves the placed content held in `root` to the end of the body in place of what the same segments placed before, one island's consecutive pieces as one run, as the server writes them. A run that names its place moves there when `scan` settles the document. When the island that placed a run is mounted, the old runs stay until `settleContested` knows whether the navigation kept it. */
function liftPlaced(root: ParentNode): void {
  const held = Array.from(root.querySelectorAll<HTMLTemplateElement>(`template[${PLACED_ATTR}]`));
  if (held.length === 0) return;
  const mounted = new Set(held.map((t) => t.getAttribute(PLACED_ISLAND)).filter((island): island is string => island !== null && mountedIsland(island)));
  const keys = new Set(held.map((t) => t.getAttribute(PLACED_ATTR) ?? ""));
  const before = placedPieces();
  for (const piece of before) if (keys.has(piece.key) && !(piece.island !== null && mounted.has(piece.island))) removePiece(piece);
  const placedBefore = new Set(before.flatMap((p) => p.nodes));
  let run = "";
  let end: Element | null = null;
  for (const t of held) {
    const key = t.getAttribute(PLACED_ATTR) ?? "";
    const island = t.getAttribute(PLACED_ISLAND);
    const to = t.getAttribute(PLACED_TO);
    const opens = JSON.stringify([key, island, to]);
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
  for (const island of mounted) {
    const now = placedPieces().filter((p) => p.island === island);
    contested.push({ island, fresh: now.filter((p) => !placedBefore.has(p.nodes[0])), old: now.filter((p) => placedBefore.has(p.nodes[0])) });
  }
}

/** Ends each contest `liftPlaced` left: an island the navigation kept keeps the runs its framework hydrated and the new copies go; one it replaced leaves its old runs behind for the new island's. */
function settleContested(): void {
  for (const { island, fresh, old } of contested.splice(0)) {
    const loser = mountedIsland(island) ? fresh : old;
    for (const piece of loser) removePiece(piece);
  }
}

/** Removes the placed content of every segment no longer in the document, after settling which runs a kept island keeps. */
function sweepPlaced(): void {
  settleContested();
  for (const piece of placedPieces()) if (!findRegion(piece.key)) removePiece(piece);
}

/** Mounts again each island whose content sat in a place a navigation replaced while the segment that placed it stayed, so nothing sends that content again. The framework keeps the element it placed into, which is gone, so the island mounts afresh and places its content in the new one. An island already mounted afresh has no runs left, so `places`, the elements of the places it filled before the navigation, says whether its place went. */
function remountDisplaced(before: Piece[], places: Map<string, Element[]>): void {
  const now = placedPieces();
  const islands = new Set<string>();
  for (const piece of before) {
    if (piece.island === null || piece.nodes[0].isConnected || !findRegion(piece.key)) continue;
    if (now.some((p) => p.key === piece.key && p.island === piece.island)) continue;
    islands.add(piece.island);
  }
  for (const [island, elements] of places) {
    if (before.some((p) => p.island === island)) continue;
    if (elements.some((el) => !el.isConnected) && mountedIsland(island)) islands.add(island);
  }
  for (const island of islands) remount(island);
}

/** A region's nodes, its delimiters included. */
function regionNodes(region: Region): Node[] {
  const nodes: Node[] = [];
  for (let n: Node | null = region.start; n; n = n.nextSibling) {
    nodes.push(n);
    if (n === region.end) break;
  }
  return nodes;
}

/** Replaces a region, delimiters included, with `html`. The old nodes leave the document before the new ones enter it, so the two pages never share it: a radio group, an id or a form both name. Fails when the region's parent cannot hold the replacement: the root segment's delimiters are children of the document, which admits no text nodes. */
function replaceRegion(region: Region, html: string): boolean {
  const parent = region.start.parentNode;
  if (!(parent instanceof Element)) return false;
  const template = document.createElement("template");
  writeMarkup(template, html);
  const anchor = region.end.nextSibling;
  discardRegion(region);
  for (const n of regionNodes(region)) parent.removeChild(n);
  parent.insertBefore(template.content, anchor);
  return true;
}

/** Fills a streamed slot with its content, delimited as the region its segment key names and its child segments delimited inside it, so a later navigation can diff it. */
function fillSlot(slot: number, node: SfNode, seg: Segment | null): void {
  const el = document.querySelector(`[data-sf-slot="${slot}"]`);
  if (!el) return;
  ids.segment = "";
  const template = document.createElement("template");
  writeMarkup(template, seg === null ? nodeToHtml(node, ids) : renderSegment(node, seg, ids));
  discard(el);
  el.replaceWith(template.content);
}

/** The segment a slot id resolves, from a sidecar. */
function segmentOfSlot(seg: Segment, slot: number): Segment | null {
  if (seg.s === slot) return seg;
  for (const child of seg.c) {
    const found = segmentOfSlot(child, slot);
    if (found !== null) return found;
  }
  return null;
}

/** The pending node a slot id names, anywhere under `node`. */
function pendingOf(node: SfNode, slot: number): SfNode | null {
  if (node.kind === "pending") return node.slot === slot ? node : null;
  if (node.kind === "seq" || node.kind === "client") {
    for (const child of node.children) {
      const found = pendingOf(child, slot);
      if (found) return found;
    }
  }
  return null;
}

/** What a named slot held before navigation first filled it: its fallback or nothing. Emptying the slot puts it back. */
const fallbacks = new WeakMap<Element, string>();

/** Empties what an old child segment occupies: its delimited region, delimiters included, or, while it is still streaming, its slot element. The `<sf-s>` around it stays for the next fill, holding its fallback again. */
function removeChild(old: Segment): boolean {
  const region = findRegion(old.k);
  if (region) {
    const parent = region.start.parentNode;
    discardRegion(region);
    let node: Node | null = region.start;
    while (node) {
      const next: Node | null = node.nextSibling;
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

/** The `<sf-s data-sf-name>` a kept layout region holds for `name`: the one under the layout's own island, not a nested one's, or, for a layout nothing mounts, the one directly in the region's markup. */
function namedSlotOf(region: Region, name: string): Element | null {
  const island = islandOf(region);
  if (!island) {
    for (let n: Node | null = region.start.nextSibling; n && n !== region.end; n = n.nextSibling) {
      if (!(n instanceof Element)) continue;
      const found = n.matches(`sf-s[data-sf-name="${name}"]`) ? [n] : Array.from(n.querySelectorAll(`sf-s[data-sf-name="${name}"]`));
      for (const slot of found) {
        const above = slot.parentElement?.closest("sf-i");
        if (!above || !isBetween(above, region)) return slot;
      }
    }
    return null;
  }
  return owned(island.el, `sf-s[data-sf-name="${name}"]`)[0] ?? null;
}

/** A region a navigation took out of the document with activity on: its nodes with their delimiters, the segment they render, the store contributions of its segments and their regions and the session generation it left under. */
interface Held {
  nodes: Node[];
  seg: Segment;
  seeds: Contribution[];
  state: string;
}

/** Held regions by segment key, the least recently held first. */
const held = new Map<string, Held>();
let heldLimit = 10;
/** Whether the navigation being applied holds what it replaces and puts back what it finds held. */
let holding = false;
/** Whether the navigation being applied is a step through history that names no activity, which holds what it replaces and puts back what it finds held wherever a page is held for where it goes. */
let stepping = false;
/** The paused islands the navigation being applied showed again, settling once each is shown. */
let revealing: Promise<void>[] = [];

/** The scroll each history entry was left at, by the id its state carries. A link reads it just before the patch and a step through history in the `popstate` listener, before the browser restores the entry it steps to; either is ahead of anything that moves it, since the browser anchors the scroll on an insertion and clamps it on a removal. */
const scrolls = new Map<string, { x: number; y: number }>();
/** The id of the history entry the document shows. */
let entry = "";
let entries = 0;

function newEntry(): string {
  return `${Date.now().toString(36)}.${(entries++).toString(36)}`;
}

function entryOf(state: unknown): string | null {
  const id = state !== null && typeof state === "object" ? (state as { sfEntry?: unknown }).sfEntry : undefined;
  return typeof id === "string" ? id : null;
}

/** The id of the entry history shows now, written into its state when it has none. */
function adoptEntry(): string {
  const state: unknown = history.state;
  const id = entryOf(state);
  if (id !== null) return id;
  const fresh = newEntry();
  history.replaceState({ ...(state !== null && typeof state === "object" ? state : {}), sfEntry: fresh }, "");
  return fresh;
}

function leave(): void {
  scrolls.set(entry, { x: window.scrollX, y: window.scrollY });
}

/** Ends what a held region's islands still hold and forgets it. */
function dropHeld(entry: Held): void {
  for (const node of entry.nodes) if (node instanceof Element) discard(node);
}

/** Drops every held region, which is what a mutation or a move of the session calls for. */
function clearHeld(): void {
  for (const entry of held.values()) dropHeld(entry);
  held.clear();
}

/** Takes a region's nodes out of the document and holds them under `key` with its segments' store contributions, its islands released, dropping the oldest held region past the limit. */
function holdRegion(key: string, region: Region, seg: Segment): void {
  const nodes = regionNodes(region);
  for (const node of nodes) if (node instanceof Element) release(node);
  for (const node of nodes) node.parentNode?.removeChild(node);
  const before = held.get(key);
  if (before) dropHeld(before);
  held.delete(key);
  held.set(key, { nodes, seg, seeds: take(segmentKeys(seg)), state: sessionState() });
  while (held.size > heldLimit) {
    const [oldest, entry] = held.entries().next().value as [string, Held];
    dropHeld(entry);
    held.delete(oldest);
  }
}

/** The region held for `key` under the current session generation, taken out of the store. A region held under an older generation is dropped with every other one held then. */
function takeHeld(key: string): Held | null {
  const entry = held.get(key);
  if (!entry) return null;
  held.delete(key);
  if (entry.state === sessionState()) return entry;
  dropHeld(entry);
  for (const [other, rest] of held) {
    if (rest.state === entry.state) {
      dropHeld(rest);
      held.delete(other);
    }
  }
  return null;
}

/** Replaces a region the way `replaceRegion` does but holds the old nodes rather than ending them, out of the document before the new ones enter it. When nodes are held for `seg` they go back in its place, so the DOM and the custom elements keep what the visitor left. They are morphed to what the payload renders now only when it renders something else. */
function holdAndReplace(old: Segment, region: Region, node: SfNode, seg: Segment): boolean {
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
  for (const n of back.nodes) parent.insertBefore(n, anchor);
  restore(back.seeds);
  for (const n of back.nodes) if (n instanceof Element) revealing.push(resume(n));
  if (renderedSame(back.seg, seg) && settleIslands(seg.k, node, seg)) return true;
  return morphStatic(seg.k, node, seg, false, "kept");
}

/** The island markers among `nodes` that sit in no other island's markup, in document order. */
function topMarkers(nodes: Node[]): Element[] {
  const out: Element[] = [];
  for (const n of nodes) {
    if (!(n instanceof Element)) continue;
    const found = n.tagName === "SF-I" ? [n] : Array.from(n.querySelectorAll("sf-i"));
    for (const el of found) {
      const above = el.parentElement?.closest("sf-i");
      if (!above || !nodes.some((root) => root === above || root.contains(above))) out.push(el);
    }
  }
  return out;
}

/** Settles the islands of a region the payload renders the same and leaves every other node as it stands: each top-level marker takes the payload's props when it is still mounted and the payload's marker when `release` ended it. False when the markers do not pair up, which leaves the caller to morph. */
function settleIslands(key: string, node: SfNode, seg: Segment): boolean {
  const region = findRegion(key);
  if (!region) return false;
  const template = document.createElement("template");
  writeMarkup(template, renderSegment(node, seg, ids));
  const live = topMarkers(regionNodes(region));
  const fresh = topMarkers(Array.from(template.content.childNodes));
  if (live.length !== fresh.length || live.some((el, i) => el.getAttribute("data-sf-module") !== fresh[i].getAttribute("data-sf-module"))) return false;
  const sources = regionSources(node, ids);
  const hooks: MorphHooks = { nested: (current, next) => takeIsland(current, next, sources, hooks), values: "kept" };
  live.forEach((el, i) => takeIsland(el, fresh[i], sources, hooks));
  return true;
}

/** Whether two segment trees render the same DOM: each segment's digest agrees, child segments included. */
function renderedSame(a: Segment, b: Segment): boolean {
  if (a.k !== b.k || a.d === undefined || a.d !== b.d || a.c.length !== b.c.length) return false;
  return a.c.every((child, i) => child.n === b.c[i].n && renderedSame(child, b.c[i]));
}

/** Replaces what an old child segment occupies: its delimited region, or, while it is still streaming, its slot element. `seg` is the segment `node` renders as, null for a pending node written bare. */
function replaceChild(old: Segment, node: SfNode, seg: Segment | null): boolean {
  const html = () => (seg === null ? nodeToHtml(node, ids) : renderSegment(node, seg, ids));
  const region = findRegion(old.k);
  if (region && seg !== null && (holding || (stepping && held.has(seg.k)))) return holdAndReplace(old, region, node, seg);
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

/** The island a kept region holds, when its node is one: the first `sf-i` between the delimiters, with its props script. */
function islandOf(region: Region): { el: Element; script: Element | null } | null {
  for (let n: Node | null = region.start.nextSibling; n && n !== region.end; n = n.nextSibling) {
    if (n instanceof Element && n.tagName === "SF-I") {
      const next = n.nextSibling;
      const script = next instanceof Element && next.tagName === "SCRIPT" && next.getAttribute("data-sf-props") === n.id ? next : null;
      return { el: n, script };
    }
  }
  return null;
}

/** Hands a kept island the props the new payload carries, the regions the payload describes inside it and the markup of its children region, so it re-renders in place with its DOM and its state and the islands nested under it follow. Its props script is rewritten for the next mount. */
function patchProps(region: Region, node: SfNode): boolean {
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

/** Walks old and new segment spines together. A segment whose digest the two payloads agree on rendered the same, so its DOM is kept whatever its key became; otherwise the first key mismatch swaps that region from the new payload. With `keep`, a mismatch of the same module is morphed in place instead, so every island its new markup places again keeps its DOM and its state, unless the new segment carries a slot over untouched, which its markup does not hold. A kept region whose node is an island takes the new props in place. Children pair by slot name: a slot the new payload fills and the old did not is written into the layout's `<sf-s data-sf-name>`, a slot it no longer fills is emptied and a slot it says to keep carries over untouched. Slot-addressed children resolve through S rows instead. */
function diff(oldSeg: Segment, newSeg: Segment, newNode: SfNode, force: boolean, keep: boolean): boolean {
  const swap = () => replaceChild(oldSeg, newNode, newSeg);
  const paired = moduleOf(oldSeg.k) === moduleOf(newSeg.k);
  const same = paired && oldSeg.d !== undefined && oldSeg.d === newSeg.d;
  const morphs = keep && paired && (newNode.kind === "client" || !newSeg.keep?.length);
  let key = oldSeg.k;
  if (oldSeg.k !== newSeg.k) {
    // A region that cannot be replaced is the root, whose delimiters are
    // children of the document. Same module means the same chrome, so the
    // change is below it: retag the delimiter and descend rather than
    // demanding a full load.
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
  const named = newSeg.c.every((c) => c.n !== undefined) && oldSeg.c.every((c) => c.n !== undefined);
  if (!named && oldSeg.c.length !== newSeg.c.length) return swap();
  // A static segment whose children are segments is morphed once they have
  // been diffed, so each child is kept or replaced by its own rule and the
  // morph keeps whatever islands the children now place.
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
  const carried: Segment[] = [];
  if (named) {
    for (const oldChild of oldSeg.c) {
      if (newSeg.c.some((c) => c.n === oldChild.n)) continue;
      if (untouched.includes(oldChild.n ?? "")) {
        carried.push(oldChild);
        continue;
      }
      if (!removeChild(oldChild)) return false;
    }
  }
  for (let i = 0; i < newSeg.c.length; i++) {
    const newChild = newSeg.c[i];
    const oldChild = named ? oldSeg.c.find((c) => c.n === newChild.n) : oldSeg.c[i];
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
      // Streaming again: the old child's place takes the slot with its
      // fallback; the resolution fills it with the delimited content.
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

/** The island regions a static segment's markup holds directly: every `<sf-s data-sf-island data-sf-region>` between the delimiters that is not inside another island's own markup, by region key. Islands nested in a root move with the root. */
function islandRegionsIn(region: Region): Map<string, Element> {
  const out = new Map<string, Element>();
  for (let n: Node | null = region.start.nextSibling; n && n !== region.end; n = n.nextSibling) {
    if (!(n instanceof Element)) continue;
    const found = n.matches("sf-s[data-sf-island][data-sf-region]") ? [n] : [];
    found.push(...Array.from(n.querySelectorAll("sf-s[data-sf-island][data-sf-region]")));
    for (const slot of found) {
      const above = slot.parentElement?.closest("sf-i");
      if (above && isBetween(above, region)) continue;
      const key = slot.getAttribute("data-sf-region");
      if (key) out.set(key, slot);
    }
  }
  return out;
}

/** Whether `el` sits between a region's delimiters. */
function isBetween(el: Element, region: Region): boolean {
  for (let n: Node | null = region.start.nextSibling; n && n !== region.end; n = n.nextSibling) {
    if (n === el || (n instanceof Element && n.contains(el))) return true;
  }
  return false;
}

/** Patches a static segment's markup in place by the rules of `morph`, so every element that stands where it stood keeps its DOM, a scrolled pane its scroll and a focused control its value. An island the new payload places again, by region key, keeps its root and its state wherever in the region it stood and takes the new props in place. A root nothing has mounted yet reads the rewritten props script when its turn comes. Only what the server changed since it last wrote the region is applied, so what a script set on it stays. False when the region is not in the document, which leaves the caller to swap. */
function morphStatic(key: string, node: SfNode, seg: Segment, slotsSettled = false, values?: "kept"): boolean {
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
  const hooks: MorphHooks = {
    nested: (current, next) => takeIsland(current, next, sources, hooks),
    adopt: (found) => (found.startsWith("region:") ? (kept.get(found.slice("region:".length)) ?? null) : null),
    drop: (node) => {
      if (node instanceof Element) discard(node);
    },
    opaque: slotsSettled ? isSegmentSlot : undefined,
    values,
    imported: (node) => recordWritten([node]),
  };
  morphNodes(parent, old, fresh, region.end.nextSibling, hooks, before);
  recordMorphed(region.start, fresh);
  return true;
}

/** A layout's region for a child segment, its page or a named slot, whose contents the child's own diff settles. */
function isSegmentSlot(el: Element): boolean {
  return el.tagName === "SF-S" && !el.hasAttribute("data-sf-island") && !el.hasAttribute(CHILDREN_ATTR);
}

/** An island marker the new markup places again. A root that was scheduled, under a region the payload describes, keeps its DOM and its state: its props script and the island take the new props. Any other marker is swapped for the new one, whose props script is patched in beside it for the next scan to mount. */
function takeIsland(current: Element, next: Element, sources: ReturnType<typeof regionSources>, hooks: MorphHooks): void {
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
  recordWritten([imported]);
  if (script && wanted?.tagName === "SCRIPT") morphElement(script, wanted, hooks);
}

/** Whether a segment nothing mounts has to be replaced, child segments included: its own markup changed. Nothing else can carry new markup into it. The root is never one: its own markup is the document, whose head `applyHead` already handles. */
function staticChanged(oldSeg: Segment, newSeg: Segment, same: boolean, force: boolean): boolean {
  const known = oldSeg.d !== undefined && newSeg.d !== undefined;
  if (newSeg.c.length === 0) return known ? !same : force;
  return oldSeg.n !== undefined && known && !same;
}

/** The segment an intercepted payload fills its slot with: the child, of the segment that keeps its page, that is not kept. */
function interceptChild(seg: Segment): Segment | null {
  if (seg.keep?.includes("content")) {
    return seg.c.find((c) => c.n !== undefined && !seg.keep?.includes(c.n)) ?? null;
  }
  for (const child of seg.c) {
    const found = interceptChild(child);
    if (found !== null) return found;
  }
  return null;
}

/** The slot an intercepted payload fills. */
function interceptSlot(seg: Segment): string | null {
  return interceptChild(seg)?.n ?? null;
}

/** The slot the current URL is rendered into, when the last navigation was intercepted; a refresh asks for the same. */
let openSlot: string | null = null;

/** The page an open intercept sits over, as it stood when the intercept opened: its segments and its head. A step back to it closes the intercept without a request. */
let beneath: { segments: Segment; head: Head } | null = null;

/** The document's head as `applyHead` would write it back. */
function headNow(): Head {
  const rows: HeadRow[] = [];
  let open = false;
  for (const node of Array.from(document.head.childNodes)) {
    if (node.nodeType === 8) {
      if (node.textContent === "sf-head") open = true;
      else if (node.textContent === "/sf-head") break;
    } else if (open && node.nodeType === 1 && !(node as Element).hasAttribute("data-sf-script")) {
      const el = node as Element;
      rows.push({ tag: el.localName, attrs: Array.from(el.attributes, (a): [string, string] => [a.name, a.value]), children: el.textContent || undefined });
    }
  }
  const description = document.head.querySelector('meta[name="description"]')?.getAttribute("content") ?? undefined;
  return { title: document.title, description, head: rows };
}

/** Closes the open intercept when `path` is the page beneath it: empties its slot and puts back that page's segments and head. False when there is none to close or `path` is another page. */
function closeIntercept(path: string): boolean {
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

/** The document's path and search as the navigator last left them, which is where the next navigation comes from. */
let currentPath = "";
/** The path the document is rooted at, which an intercept does not change: opening a drawer over the agent list puts `/settings` in the address bar while the page underneath is still `/agents`. */
let documentPath = "";
/** The pattern of the route `documentPath` matched, as the server named it. */
let documentRoute: string | null = null;

/** The request the address bar names, as a body's context has it: the path without the locale's prefix or the query, the query's values by name and the params of the route that matched. */
export interface Address {
  readonly path: string;
  readonly query: { readonly [name: string]: string };
  readonly params: { readonly [name: string]: string };
}

let address: Address | null = null;
/** The path and search `address` was read for. */
let addressAt = "";
const addressListeners = new Set<() => void>();

/** The pattern of the route the document was served for, from the `sf-route` the server wrote in its head. */
function servedRoute(): string | null {
  return document.head.querySelector('meta[name="sf-route"]')?.getAttribute("content") ?? null;
}

/** The params `path` gives the route `pattern`: `{id}` takes one segment and `{*rest}` what is left. Empty when the path is not the pattern's. */
function paramsOf(pattern: string, path: string): { [name: string]: string } {
  const params: { [name: string]: string } = {};
  const wanted = pattern.split("/").filter((part) => part !== "");
  const given = path.split("/").filter((part) => part !== "");
  for (let i = 0; i < wanted.length; i++) {
    const part = wanted[i] as string;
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

function decodeSegment(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

function addressOf(pathAndSearch: string, pattern: string | null): Address {
  const cut = pathAndSearch.indexOf("?");
  let path = cut === -1 ? pathAndSearch : pathAndSearch.slice(0, cut);
  const tag = currentLocale();
  if (tag && (path === `/${tag}` || path.startsWith(`/${tag}/`))) path = path.slice(tag.length + 1) || "/";
  const query: { [name: string]: string } = {};
  new URLSearchParams(cut === -1 ? "" : pathAndSearch.slice(cut)).forEach((value, name) => {
    query[name] = value;
  });
  return { path, query, params: pattern === null ? {} : paramsOf(pattern, path) };
}

function setAddress(pathAndSearch: string, pattern: string | null): void {
  address = addressOf(pathAndSearch, pattern);
  addressAt = pathAndSearch;
  addressListeners.forEach((listener) => listener());
}

/** The request the address bar names. The same object until the address changes, so a framework can compare by identity. An address the navigator did not set, a document loaded since or a history entry the application pushed, is read from `location` and the document's `sf-route`. */
export function currentAddress(): Address {
  const at = `${window.location.pathname}${window.location.search}`;
  if (address === null || addressAt !== at) {
    address = addressOf(at, servedRoute());
    addressAt = at;
  }
  return address;
}

/** Calls `listener` after each navigation that changes the address; the returned function stops it. */
export function subscribeAddress(listener: () => void): () => void {
  addressListeners.add(listener);
  return () => {
    addressListeners.delete(listener);
  };
}

/** Whether a payload of `version` belongs to the version that rendered this document, the `sf-version` its head carries. A payload from another version may name modules and styles this document never mapped, so the page is loaded whole. Either side without a version is taken as the same. */
function sameVersion(version: string | null): boolean {
  const ours = typeof document === "undefined" ? null : document.head.querySelector('meta[name="sf-version"]')?.getAttribute("content") ?? null;
  return version === null || ours === null || version === ours;
}
/** True while `current` is the sidecar the document shipped, which the fill script rewrites as streamed segments land; false once a payload has replaced it. */
let documentSidecar = false;

/** The anchor whose click started the navigation in flight. It carries `data-sf-pending` until that navigation is applied or another one starts. */
let pendingAnchor: Element | null = null;
/** The anchor a click hands to the `navigate` it calls, taken as that call starts. */
let clickedAnchor: Element | null = null;
const pendingWatchers = new Set<() => void>();

function showPending(anchor: Element | null): void {
  if (anchor === pendingAnchor) return;
  pendingAnchor?.removeAttribute("data-sf-pending");
  pendingAnchor = anchor;
  anchor?.setAttribute("data-sf-pending", "");
  for (const watcher of Array.from(pendingWatchers)) watcher();
}

/** The link whose navigation is in flight, null when none is or the navigation in flight did not start from a click on one. */
export function pendingLink(): Element | null {
  return pendingAnchor;
}

/** Calls `watcher` each time the pending link changes; the returned function stops it. */
export function subscribePendingLink(watcher: () => void): () => void {
  pendingWatchers.add(watcher);
  return () => {
    pendingWatchers.delete(watcher);
  };
}

/** Sets the document's title and description meta, its theme, its scheme and its head rows from a payload's `H` row and loads the scripts it lists, each once per document; a field the row left out is left alone. */
export function applyHead(head: Head): void {
  for (const script of head.scripts ?? []) loadMarkedScript(script);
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

/** What makes two head elements the same element, whatever order their attributes were written in. */
function headElementKey(el: Element): string {
  return JSON.stringify([el.localName, Array.from(el.attributes, (a) => [a.name, a.value]).sort(), el.textContent]);
}

/** Makes the elements between the document's head marks these rows. One that is already there stays in place, so an unchanged icon or stylesheet is not fetched again, and a script row stays since it is a marker the loader already read. A document without the marks is one whose shell writes its own head, and it is left alone. The fill script's `__sfRows` does the same for a streamed document. */
function applyHeadRows(rows: HeadRow[]): void {
  const held: Element[] = [];
  let close: Node | null = null;
  let open = false;
  for (const node of Array.from(document.head.childNodes)) {
    if (node.nodeType === 8) {
      if (node.textContent === "sf-head") open = true;
      else if (node.textContent === "/sf-head") {
        close = node;
        break;
      }
    } else if (open && node.nodeType === 1 && !(node as Element).hasAttribute("data-sf-script")) {
      held.push(node as Element);
    }
  }
  if (!close) return;
  const keys = held.map(headElementKey);
  for (const row of rows) {
    const el = document.createElement(row.tag);
    for (const [name, value] of row.attrs) el.setAttribute(name, value);
    if (row.children !== undefined) el.textContent = row.children;
    const at = keys.indexOf(headElementKey(el));
    if (at === -1) document.head.insertBefore(el, close);
    else {
      keys.splice(at, 1);
      held.splice(at, 1);
    }
  }
  for (const el of held) el.remove();
}

function setRootAttribute(name: string, value: string | null): void {
  if (value === null) document.documentElement.removeAttribute(name);
  else document.documentElement.setAttribute(name, value);
}

/** The eager wave of a payload: every row up to the `G` sidecar, which closes it. */
interface Eager {
  tree: SfNode;
  segments: Segment;
  heads: Head[];
  seeds: Contribution[][];
  locale: string | null;
  catalog: Catalog | null;
  entry: string | null;
  styles: string[];
  /** The notice an action left for this response, from its `A` row. */
  notice?: SfValue;
}

/** Reads rows up to and including the sidecar, stepping the generator by hand so it stays open for the rows after. Null when the rows end first or when a resolution arrives before it. */
async function eagerOf(rows: AsyncGenerator<string>): Promise<Eager | null> {
  let tree: SfNode | null = null;
  const eager: Omit<Eager, "tree" | "segments"> = { heads: [], seeds: [], locale: null, catalog: null, entry: null, styles: [] };
  for (;;) {
    const { done, value: line } = await rows.next();
    if (done) return null;
    const row = parseRow(line);
    switch (row.tag) {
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
        return tree === null ? null : { ...eager, tree, segments: row.segments };
      case "S":
        return null;
    }
  }
}

/** False when the eager wave could not be patched in place, which leaves the caller to fall back to a full load. With `force`, a kept leaf that is not an island is replaced anyway, which is what revalidation asks for. With `keep`, a segment whose key changed within its module is morphed rather than replaced. */
function applyEager(eager: Eager, force: boolean, keep: boolean): boolean {
  if (!current) return false;
  readyRecords();
  transaction(() => {
    for (const list of eager.seeds) contribute(list);
  });
  const before = placedPieces();
  recordFilled(before);
  const places = filledPlaces();
  if (!diff(current, eager.segments, eager.tree, force, keep)) return false;
  sweepPlaced();
  remountDisplaced(before, places);
  const under = openSlot === null ? { segments: current, head: headNow() } : beneath;
  current = eager.segments;
  retain(segmentKeys(current));
  documentSidecar = false;
  openSlot = interceptSlot(eager.segments);
  beneath = openSlot === null ? null : under;
  for (const head of eager.heads) applyHead(head);
  if (!eager.heads.some((head) => head.head !== undefined)) applyHeadRows([]);
  if (eager.locale !== null) {
    if (eager.catalog !== null) addCatalog(eager.locale, eager.catalog);
    setLocale(eager.locale);
  }
  if (eager.entry !== null) loadEntry(eager.entry);
  scan(document);
  watchLinks(document);
  return true;
}

/** Every segment key in `seg`'s tree, the kept children included once `diff` carried them over. */
function segmentKeys(seg: Segment): string[] {
  const out = [seg.k];
  for (const child of seg.c) out.push(...segmentKeys(child));
  return out;
}

/** Counts navigations, so the rows still arriving for one stop applying once a later one has taken the document. */
let generation = 0;

/** Applies the rows after the sidecar as they arrive: each resolution into its slot, each head and seed as it comes, with `sf:fill` dispatched on `document` for each filled slot the way the fill script does for a streamed one. Stops at a row that cannot be read, leaving the fallbacks that stand. */
async function drain(rows: AsyncGenerator<string>, segments: Segment, gen: number): Promise<void> {
  try {
    for await (const line of rows) {
      if (gen !== generation) return;
      const row = parseRow(line);
      if (row.tag === "S") {
        const seg = segmentOfSlot(segments, row.slot);
        if (seg) seg.c = row.segments;
        fillSlot(row.slot, row.node, seg);
        scan(document);
        watchLinks(document);
        document.dispatchEvent(new CustomEvent("sf:fill", { detail: row.slot }));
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

/** A payload's rows as they arrive, readable from the first by every navigation that consumes it, before and after it is complete. */
class Feed {
  readonly lines: string[] = [];
  done = false;
  /** The session generation the page had when this was fetched; a later one means the session moved and this answers nothing. */
  state = "";
  /** When the response finished, on the clock `performance.now` reads; 0 while it is still arriving. */
  at = 0;
  /** Whether the response was ok, known once its headers are. */
  readonly ok: Promise<boolean>;
  /** The request failed before any response arrived: the browser is offline or the server did not answer. */
  unreachable = false;
  /** The response's HTTP status, 0 until its headers arrive. */
  status = 0;
  /** The route pattern and the trace id the response named in `x-sf-route` and `x-sf-trace`, once its headers arrive. */
  route: string | null = null;
  trace: string | null = null;
  private settle: (ok: boolean) => void = () => {};
  private waiters: (() => void)[] = [];

  constructor() {
    this.ok = new Promise((resolve) => {
      this.settle = resolve;
    });
  }

  open(ok: boolean): void {
    this.settle(ok);
  }

  push(line: string): void {
    this.lines.push(line);
    this.wake();
  }

  finish(): void {
    this.done = true;
    this.at = performance.now();
    this.settle(false);
    this.wake();
  }

  private wake(): void {
    const waiting = this.waiters;
    this.waiters = [];
    for (const wake of waiting) wake();
  }

  /** Resolves once every row has landed. */
  async whole(): Promise<void> {
    while (!this.done) {
      await new Promise<void>((resolve) => this.waiters.push(resolve));
    }
  }

  async *read(): AsyncGenerator<string> {
    for (let i = 0; ; i++) {
      while (i >= this.lines.length) {
        if (this.done) return;
        await new Promise<void>((resolve) => this.waiters.push(resolve));
      }
      yield this.lines[i];
    }
  }
}

/** Starts fetching a payload and hands back its feed at once; the rows land in it as the body streams. */
function fetchFeed(url: URL, headers: Record<string, string>): Feed {
  const feed = new Feed();
  void (async () => {
    let res: Response | undefined;
    try {
      res = await fetch(payloadUrl(url), { headers });
      feed.status = res.status;
      feed.route = res.headers.get("x-sf-route");
      feed.trace = res.headers.get("x-sf-trace");
      const payload = res.ok || (res.headers.get("content-type") ?? "").includes("x-sf-payload");
      feed.open(payload);
      if (!payload) return;
      for await (const line of linesOf(res)) feed.push(line);
    } catch {
      if (!res) feed.unreachable = true;
    } finally {
      feed.finish();
    }
  })();
  return feed;
}

/** Payload feeds by where the navigation comes from and where it goes, complete or still arriving. */
const cache = new Map<string, Feed>();
let cacheMs = 30_000;

/** A held feed answers while it is still arriving and for `cacheMs` after it finished, under the session generation it was fetched in. */
function fresh(feed: Feed): boolean {
  return (!feed.done || performance.now() - feed.at < cacheMs) && feed.state === sessionState();
}

/** The cookie the host writes beside the session cookie whenever it saves a written session, a fresh value each time. Whatever posted the write, the client's own `action`, a form another library sent or a tab beside this one, the generation moves; every payload fetched under the old one is stale. Empty where there is no cookie or no document. */
const STATE_COOKIE = "sf_state=";

function sessionState(): string {
  if (typeof document === "undefined" || typeof document.cookie !== "string") return "";
  for (const part of document.cookie.split(";")) {
    const cookie = part.trim();
    if (cookie.startsWith(STATE_COOKIE)) return cookie.slice(STATE_COOKIE.length);
  }
  return "";
}

export type PrefetchTiming = "hover" | "viewport" | "none";

/** How a navigation asks for its payload: `from` is the document's path, which lets the server intercept the target into a live layout's slot and marks the links inside the intercept by the page it opens over; `into` names that slot outright, with `from` sent for the marks alone; neither is a full page. */
interface Ask {
  from: string | null;
  into: string | null;
}

export interface NavigateOptions {
  /** The document's rendering of the target, never an intercept. */
  full?: boolean;
  /** Renders the target into this slot of the nearest live layout that declares it. */
  into?: string;
  /** Replaces the current history entry rather than adding one. */
  replace?: boolean;
  /** Whether a segment whose key changed but whose module did not is morphed in place, keeping every island its new markup places again with its DOM and its state, rather than replaced. Defaults to true when the target has the current pathname, which means only the query changed. Otherwise it defaults to false. */
  keep?: boolean;
  /** Whether the window scrolls to the element the target's fragment names or to the top when it names none. Defaults to true; false leaves the window where it is. */
  scroll?: boolean;
  /** Whether the swap runs inside a view transition, over the document's `transitions` setting. */
  transition?: boolean;
  /** Whether the navigation holds the regions it replaces and puts back one held for where it goes, over the document's `activity` setting. */
  activity?: boolean;
}

function askFor(options: NavigateOptions): Ask {
  if (options.full) return { from: null, into: null };
  if (options.into) return { from: documentPath, into: options.into };
  return { from: currentPath, into: null };
}

function askOf(anchor: Element): NavigateOptions {
  const keep = anchor.getAttribute("data-sf-keep");
  const transition = anchor.getAttribute("data-sf-transition");
  const activity = anchor.getAttribute("data-sf-activity");
  return { full: anchor.hasAttribute("data-sf-full"), into: anchor.getAttribute("data-sf-into") ?? undefined, keep: keep === null ? undefined : keep !== "false", transition: transition === null ? undefined : transition !== "none", activity: activity === null ? undefined : activity !== "none" };
}

function headersOf(ask: Ask): Record<string, string> {
  const headers: Record<string, string> = {};
  if (ask.from !== null) headers["x-sf-from"] = ask.from;
  if (ask.into !== null) headers["x-sf-into"] = ask.into;
  const held = currentLocale();
  if (held && catalog(held) !== null) headers["x-sf-catalog"] = held;
  return headers;
}

export interface NavigationOptions {
  /** When a link's payload is fetched ahead of its click: on hover, focus or touch; as the link enters the viewport; or never. A link's own `data-sf-prefetch` overrides it. Defaults to `"hover"`. */
  prefetch?: PrefetchTiming;
  /** How long a fetched payload answers a navigation before it is fetched again. Defaults to 30 seconds. */
  cacheMs?: number;
  /** Whether a navigation swaps the page inside a view transition, `document.startViewTransition`, so the browser animates from the old page to the new one. A link's own `data-sf-transition` overrides it. Skipped where the browser has no view transitions, when the visitor prefers reduced motion and when the tab is hidden. Defaults to false. */
  transitions?: boolean;
  /** Whether a navigation keeps the page it leaves, out of the document, so a later navigation back to it, by a link or through history, puts it back as the visitor left it: its DOM, a custom element's state, a video's position and, through history, the window's scroll. An island whose framework would keep running while detached, Vue's and React's before 19.2, is unmounted instead and mounts afresh when the page comes back. A link's own `data-sf-activity` overrides it. A mutation, a refresh and a move of the session drop what is held. Defaults to false. */
  activity?: boolean;
  /** How many pages `activity` holds, the least recently left dropped first. Defaults to 10. */
  activityLimit?: number;
}

/** The document's view transition setting for a navigation that names none. */
let fallbackTransitions = false;
/** The document's activity setting for a navigation that names none. */
let fallbackActivity = false;

/** Runs `update` inside a view transition when `wanted` and the browser can, else at once; resolves once `update` has run. */
async function transitioned(wanted: boolean, update: () => void | Promise<void>): Promise<void> {
  const start = (document as Document & { startViewTransition?: (cb: () => void | Promise<void>) => { updateCallbackDone: Promise<void> } }).startViewTransition;
  const reduced = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (!wanted || typeof start !== "function" || reduced || document.visibilityState === "hidden") {
    await update();
    return;
  }
  await start.call(document, update).updateCallbackDone.catch(() => {});
}

function payloadUrl(url: URL): string {
  return `${url.pathname}${url.search}${url.search ? "&" : "?"}__payload`;
}

function cacheKey(url: URL, ask: Ask): string {
  return `${ask.from ?? ""}|${ask.into ?? ""}|${url.pathname}${url.search}`;
}

/** Fetches a payload into the cache; a response that is not ok leaves the cache without it. */
function fetchPayload(url: URL, ask: Ask): Feed {
  const key = cacheKey(url, ask);
  const feed = fetchFeed(url, headersOf(ask));
  feed.state = sessionState();
  cache.set(key, feed);
  void feed.ok.then((ok) => {
    if ((!ok || feed.status >= 400) && cache.get(key) === feed) cache.delete(key);
  });
  return feed;
}

/** The route's payload from the cache while it is fresh, else fetched and cached. A held feed from before the session moved is dropped on the way past, along with every other one fetched under that generation. */
function payloadFor(url: URL, ask: Ask): Feed {
  const held = cache.get(cacheKey(url, ask));
  if (held && fresh(held)) return held;
  if (held && held.state !== sessionState()) {
    for (const [key, feed] of cache) if (feed.state === held.state) cache.delete(key);
  }
  return fetchPayload(url, ask);
}

/** The document's timing for a link that names none. */
let fallbackPrefetch: PrefetchTiming = "hover";

/** A link's own timing, else the document's. */
function timingOf(anchor: Element): PrefetchTiming {
  const own = anchor.getAttribute("data-sf-prefetch");
  return own === "hover" || own === "viewport" || own === "none" ? own : fallbackPrefetch;
}

let watched = new WeakSet<Element>();
let viewport: IntersectionObserver | null = null;

/** Drops the observer and what it watched, so a second `enableNavigation` observes the document again under the timing it was given rather than the one before it. */
function resetViewport(): void {
  viewport?.disconnect();
  viewport = null;
  watched = new WeakSet<Element>();
}

/** Observes every link under `root` whose timing is `viewport` and is not observed already; a link that enters the view is prefetched once and dropped. Called after every application, since a navigation brings new links. */
function watchLinks(root: ParentNode): void {
  if (typeof IntersectionObserver !== "function") return;
  viewport ??= new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      viewport?.unobserve(entry.target);
      void prefetch(entry.target.getAttribute("href") ?? "", askOf(entry.target));
    }
  });
  for (const anchor of Array.from(root.querySelectorAll("a[href]"))) {
    if (watched.has(anchor) || !follows(anchor) || timingOf(anchor) !== "viewport") continue;
    watched.add(anchor);
    viewport.observe(anchor);
  }
}

/** Fetches a same-origin route's payload ahead of a click so the navigation that follows applies it without a round trip. A payload already held or in flight is left alone, and so is the page being shown, whose link the pointer rests on after every view transition. Resolves once the payload has arrived whole. */
export async function prefetch(href: string, options: NavigateOptions = {}): Promise<void> {
  const url = new URL(href, window.location.href);
  if (url.origin !== window.location.origin) return;
  if (!options.full && !options.into && `${url.pathname}${url.search}` === currentPath) return;
  url.hash = "";
  await payloadFor(url, askFor(options)).whole();
}

/** Drops every held payload, which is what a mutation calls for. */
export function clearRouterCache(): void {
  cache.clear();
  clearHeld();
}

/** Revalidation after a mutation: drops the router cache, re-fetches the current route's payload and applies it, every kept island taking its new props in place and every kept region that is not an island replaced, so layouts and pages keep their DOM and their state while what they show follows the mutation. Calls made while one runs share one more run after it, so a burst fetches twice at most. */
export function refresh(): Promise<void> {
  if (refreshing) {
    again = true;
    return refreshing;
  }
  refreshing = (async () => {
    try {
      do {
        again = false;
        await refreshOnce();
      } while (again);
    } finally {
      refreshing = null;
    }
  })();
  return refreshing;
}

/** The refresh running now, which a call that arrives during it joins. `again` is set when one arrived and runs it once more when it is done, so the page ends at what the last call asked for. */
let refreshing: Promise<void> | null = null;
let again = false;

async function refreshOnce(): Promise<void> {
  const bail = () => window.location.reload();
  if (!current) return bail();
  cache.clear();
  clearHeld();
  const gen = ++generation;
  const feed = fetchFeed(new URL(window.location.href), headersOf({ from: null, into: openSlot }));
  if (!(await feed.ok)) return feed.unreachable ? undefined : bail();
  const rows = feed.read();
  const eager = await eagerOf(rows).catch(() => null);
  if (gen !== generation) return;
  // Before the swap, so the response's own stylesheets are in the document by
  // the time its markup is and the browser never paints it unstyled.
  if (eager) await addStyles(eager.styles);
  if (gen !== generation) return;
  if (!eager || !patch(eager, true, false)) return bail();
  pruneStyles(eager.styles);
  announce();
  announceNotice(eager);
  await drain(rows, eager.segments, gen);
}

/** Tells whatever else works on the document that the navigator has just applied a payload to it: the eager wave of a navigation or a refresh, before its deferred segments arrive. A library that wires the markup it finds, htmx for one, processes the document again on it. */
function announce(): void {
  document.dispatchEvent(new CustomEvent("sf:navigate", { detail: { path: currentPath } }));
}

/** Dispatches `sf:notice` for the notice a payload carries, once per payload that carries one, so a page hears every notice an action leaves however alike two of them render. */
function announceNotice(eager: Eager): void {
  if (eager.notice === undefined) return;
  document.dispatchEvent(new CustomEvent("sf:notice", { detail: { message: eager.notice } }));
}

/** Drops `feed` from the held payloads: one that carries a notice was made for one response, so no later visit is answered from it. */
function forget(feed: Feed): void {
  for (const [key, held] of cache) if (held === feed) cache.delete(key);
}

/** `applyEager` with a throw counted as a patch that failed. */
function patch(eager: Eager, force: boolean, keep: boolean): boolean {
  try {
    const applied = applyEager(eager, force, keep);
    if (!applied) console.warn("sf: the payload could not be patched in place; loading the document instead");
    return applied;
  } catch (err) {
    console.warn("sf: patching the payload threw; loading the document instead", err);
    return false;
  }
}

/** Scrolls to the element a fragment names, by id and then by an anchor's name, the way a browser does; to the top when it names none. */
function scrollToFragment(hash: string): void {
  let id = hash.slice(1);
  try {
    id = decodeURIComponent(id);
  } catch {
    // A malformed escape is looked up as written.
  }
  const target = id ? (document.getElementById(id) ?? Array.from(document.querySelectorAll("a[name]")).find((a) => a.getAttribute("name") === id)) : null;
  if (target) target.scrollIntoView();
  else window.scrollTo(0, 0);
}

/** Navigates to `href` by payload, from the document's current path unless `options` say otherwise. The eager wave is applied and history moves as soon as the sidecar arrives, deferred segments showing their fallbacks; each resolution fills its slot as it lands and the promise resolves once the payload has been applied whole. A navigation that changes only the query keeps the islands the page places again, unless `options.keep` says otherwise. An intercepted navigation opens in its slot without scrolling, as does one whose `options.scroll` is false; a step back or forward returns the window to where that entry was left; anything else scrolls to the element its fragment names or to the top. A fragment of the page already showing scrolls without fetching, as does a step back or forward within that page. */
/** Hears each client navigation that applied its page: the milliseconds from the call until the new page was announced, with the route pattern and trace the server named. Deferred slots still streaming are not included. */
export type NavigationListener = (route: string | null, ms: number, trace: string | null) => void;

const navigationListeners = new Set<NavigationListener>();

/** Calls `listener` after every client navigation from now on. Returns what stops it. */
export function onNavigation(listener: NavigationListener): () => void {
  navigationListeners.add(listener);
  return () => navigationListeners.delete(listener);
}

export async function navigate(href: string, push = true, options: NavigateOptions = {}): Promise<void> {
  const started = performance.now();
  const from = clickedAnchor;
  clickedAnchor = null;
  const url = new URL(href, window.location.href);
  const record = (same: boolean) => {
    entry = newEntry();
    if (options.replace || same) history.replaceState({ sfEntry: entry }, "", href);
    else history.pushState({ sfEntry: entry }, "", href);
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
  if (!(await feed.ok)) {
    if (gen === generation) window.location.assign(href);
    return;
  }
  const rows = feed.read();
  const eager = await eagerOf(rows).catch(() => null);
  if (eager?.notice !== undefined) forget(feed);
  if (gen !== generation) return;
  if (eager) await addStyles(eager.styles);
  if (gen !== generation) return;
  if (!eager) {
    window.location.assign(href);
    return;
  }
  let applied = false;
  await transitioned(options.transition ?? fallbackTransitions, async () => {
    if (gen !== generation) return;
    holding = options.activity ?? fallbackActivity;
    stepping = !push && options.activity === undefined;
    if (push) leave();
    revealing = [];
    try {
      applied = patch(eager, false, keep);
    } finally {
      holding = false;
      stepping = false;
    }
    if (!applied) return;
    pruneStyles(eager.styles);
    if (push) record(false);
    currentPath = `${url.pathname}${url.search}`;
    setAddress(currentPath, feed.route);
    let back: { x: number; y: number } | undefined;
    if (openSlot === null) {
      documentPath = currentPath;
      documentRoute = feed.route;
      back = push ? undefined : scrolls.get(entry);
      // A step to an entry with no recorded scroll keeps where the browser restored it.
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
  navigationListeners.forEach((listener) => listener(feed.route, took, feed.trace));
  await drain(rows, eager.segments, gen);
}

/** The page the document is showing, which is not always what the address bar says: an intercepted navigation puts the target's URL there while the page underneath stays. Empty before `enableNavigation` runs. */
export function currentDocumentPath(): string {
  return documentPath;
}

/** The path and search in the address bar as the navigator last set them: the target of the last navigation, intercepted or not. Empty before `enableNavigation` runs. */
export function currentAddressPath(): string {
  return currentPath;
}

/** The path a marked anchor is judged against, query dropped: the document's for one carrying `data-sf-current="document"`, else the address. */
function markedAgainst(anchor: Element): string {
  const at = anchor.getAttribute("data-sf-current") === "document" ? documentPath : currentPath;
  const cut = at.indexOf("?");
  return cut === -1 ? at : at.slice(0, cut);
}

/** The mark an anchor carries on `path`, by the rule its `data-sf-link` names: `page` where its href is the page being shown, `true` where the page is under a `prefix` link, `null` where neither. The href is read as written, so one carrying a query or a fragment never matches; the path a request matched holds neither. */
function markOf(anchor: Element, path: string): string | null {
  const href = anchor.getAttribute("href");
  if (href === null) return null;
  const prefix = anchor.getAttribute("data-sf-link") === "prefix";
  if (href === path) return prefix ? "true" : "page";
  return prefix && path.startsWith(prefixStart(href)) ? "true" : null;
}

/** The start of every path under a prefix link's `href`: the `href` itself when it ends in `/`, as a site's root `/billing/` does, else the `href` and a `/`. `/` marks only the root. */
export function prefixStart(href: string): string {
  return href.endsWith("/") && href !== "/" ? href : `${href}/`;
}

/** Brings every `<a data-sf-link>` under `root` to the page it is judged against: the address for most, the page beneath an open intercept for one that says `data-sf-current="document"`. The server writes the mark at first paint; this keeps it right across a navigation, which re-renders the page segment and leaves the layout holding the nav alone. */
export function markLinks(root: ParentNode = document): void {
  for (const anchor of Array.from(root.querySelectorAll("a[data-sf-link]"))) {
    const mark = markOf(anchor, markedAgainst(anchor));
    if (mark === null) anchor.removeAttribute("aria-current");
    else anchor.setAttribute("aria-current", mark);
  }
}

/** The page the document is showing, under another locale: its path with the current locale's prefix replaced by `to`. Nothing else is rewritten and a path given explicitly is used as it stands. This is what a language switcher links to, so choosing a language keeps the reader where they are instead of sending them wherever the switcher happens to live. */
export function localePath(to: string, from?: string): string {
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

/** Whether the navigator follows `anchor`: not one marked as the browser's, one that saves a file or one that opens in another tab or frame. */
function follows(anchor: Element): boolean {
  if (anchor.hasAttribute("data-sf-native") || anchor.hasAttribute("download")) return false;
  const target = (anchor.getAttribute("target") ?? "").toLowerCase();
  return target === "" || target === "_self";
}

function linkOf(target: EventTarget | null): Element | null {
  const anchor = (target as Element | null)?.closest?.("a[href]") ?? null;
  return anchor && follows(anchor) ? anchor : null;
}

/** The document the navigator is wired to. The sidecar it holds is the document's first paint, stale after any applied payload, so a second call on the same document keeps the spine the last navigation installed rather than reading it again. */
let wired: Document | null = null;

/** Reads the sidecar the server embedded, intercepts same-origin link clicks, prefetches links when they are hovered, focused or touched; or as they enter the viewport where one asks for that. It owns history from then on. A second call on the same document, which a mounted site's entry module makes when a payload imports it, keeps the spine, the paths and the listeners the first one installed and changes only the options it names. */
/** Whether `enableNavigation` has wired the document, so the navigator answers a step through history. */
export function navigates(): boolean {
  return typeof document !== "undefined" && wired === document;
}

export function enableNavigation(options: NavigationOptions = {}): void {
  const g = globalThis as { __sf?: Record<string, unknown> };
  g.__sf = Object.assign(g.__sf ?? {}, { refresh });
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
  document.addEventListener("click", (event) => {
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
  const warm = (event: Event) => {
    const anchor = linkOf(event.target);
    if (!anchor || timingOf(anchor) !== "hover") return;
    void prefetch(anchor.getAttribute("href") ?? "", askOf(anchor));
  };
  document.addEventListener("mouseover", warm);
  document.addEventListener("focusin", warm);
  document.addEventListener("touchstart", warm, { passive: true });
  watchLinks(document);
  document.addEventListener("sf:fill", () => {
    if (documentSidecar && sidecar?.textContent) current = JSON.parse(sidecar.textContent);
    watchLinks(document);
    markLinks();
  });
  window.addEventListener("popstate", () => {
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
