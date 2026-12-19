import { subscribeMessages } from "./locale.js";
import { decodeValue, SfValue } from "./values.js";
import { segmentAround, segmentShown } from "./rendered.js";

/** A store key: the string it is, carrying the type of what it holds. */
export type StoreKey<T> = string & { readonly __store?: T };

/** `key<number>("cart/count")`: a typed name for a store key. The build reads it through an import, so a key declared in one module and used in another still lowers. */
export function key<T>(id: string): StoreKey<T> {
  return id as StoreKey<T>;
}

export type StoreListener = (value: unknown, key: string) => void;

/** What one segment of the route seeded: `k` its segment key, `p` the slot names from the root down to it and `v` the values. The store is the merge of every contribution it holds, a deeper segment winning a key an outer one also sets and, at one depth, the later slot name, so the merge comes out the same whatever order the segments arrived in. */
export interface Contribution {
  k: string;
  p: string[];
  v: { [key: string]: unknown };
  /** The segment's defaults: under every segment's `v` in the merge and under a write an island holds, so a visitor's choice survives the route seeding again. */
  d?: { [key: string]: unknown };
  /** On a promise, the keys a deferred segment will seed once it resolves; its `v` is empty and its seed replaces it. */
  w?: string[];
  /** The segment whose region holds the markup that carried this contribution, for a fragment's seed of a segment the document does not show: it stays while that segment does. */
  o?: string;
}

/** The contribution `seed()` writes: a plain map of values, outermost of all, patched by each call. */
const PLAIN = "$seed";

const contributions = new Map<string, Contribution>();
/** The merge of `contributions`, kept current. */
let merged = new Map<string, unknown>();
/** What islands wrote, over the merge; a contribution that lands for a key clears its write. */
const writes = new Map<string, unknown>();
const derivedValues = new Map<string, unknown>();
const listeners = new Map<string, Set<StoreListener>>();

interface Derived {
  sources: string[];
  compute: (read: <T>(k: StoreKey<T>) => T | undefined) => unknown;
}

const derived = new Map<string, Derived>();

let depth = 0;
let dirtied: Set<string> | null = null;

function notify(k: string): void {
  if (dirtied) {
    dirtied.add(k);
    return;
  }
  dispatch(k);
}

function dispatch(k: string): void {
  for (const [id, entry] of derived) {
    if (id !== k && entry.sources.includes(k)) recompute(id);
  }
  const set = listeners.get(k);
  if (!set) return;
  for (const listener of Array.from(set)) listener(effective(k), k);
}

function recompute(id: string): void {
  const entry = derived.get(id);
  if (!entry) return;
  const before = effective(id);
  const value = entry.compute(<T,>(k: StoreKey<T>) => effective(k) as T | undefined);
  derivedValues.set(id, value);
  if (!Object.is(before, value)) notify(id);
}

/** The value a key reads as: an island's write, else a derived value, else the merge. */
function effective(k: string): unknown {
  if (writes.has(k)) return writes.get(k);
  if (derivedValues.has(k)) return derivedValues.get(k);
  return merged.get(k);
}

function has(k: string): boolean {
  return writes.has(k) || derivedValues.has(k) || merged.has(k);
}

/** The application's `[store] slot_order`, read off the document as `data-sf-slot-order`: a slot named in it comes after every slot that is not and the later name wins; slots it leaves out stand in name order. */
let slotOrder: string[] = [];

/** A deeper contribution is later; at one depth the slot names decide, by `slotOrder` then by name. The server merges by the same rule. */
function order(a: Contribution, b: Contribution): number {
  if (a.p.length !== b.p.length) return a.p.length - b.p.length;
  for (let i = 0; i < a.p.length; i++) {
    if (a.p[i] === b.p[i]) continue;
    const [x, y] = [slotOrder.indexOf(a.p[i]), slotOrder.indexOf(b.p[i])];
    if (x !== y) return x - y;
    return a.p[i] < b.p[i] ? -1 : 1;
  }
  return 0;
}

function samePath(a: string[], b: string[]): boolean {
  return a.length === b.length && a.every((name, i) => name === b[i]);
}

/** Whether a deferred segment has yet to seed `k`: a promise awaits it and outranks every contribution holding it, so the value the store holds now is about to be replaced. A derived key is pending exactly while a source it reads is. The server decides the same way which islands to hold. */
export function isPending(k: string): boolean {
  return pendingIn(k, new Set());
}

function pendingIn(k: string, seen: Set<string>): boolean {
  if (seen.has(k)) return false;
  seen.add(k);
  const entry = derived.get(k);
  if (entry) return entry.sources.some((source) => pendingIn(source, seen));
  for (const promise of contributions.values()) {
    if (!promise.w?.includes(k)) continue;
    const outranked = Array.from(contributions.values()).some((c) => c.k !== promise.k && k in c.v && order(c, promise) >= 0);
    if (!outranked) return true;
  }
  return false;
}

interface Waiter {
  keys: string[];
  resolve: () => void;
}

const waiters = new Set<Waiter>();
const settling = new Map<string, Promise<void>>();

/** Resolves once none of `keys` is pending, at once when none is. One promise per pending key set while it waits, so a component suspending on it is handed the same promise on every render. */
export function whenSettled(keys: string[]): Promise<void> {
  const waiting = keys.filter(isPending);
  if (waiting.length === 0) return Promise.resolve();
  const id = waiting.slice().sort().join("\u0000");
  const held = settling.get(id);
  if (held) return held;
  const promise = new Promise<void>((resolve) => waiters.add({ keys: waiting, resolve }));
  settling.set(id, promise);
  void promise.then(() => settling.delete(id));
  return promise;
}

function release(): void {
  for (const waiter of Array.from(waiters)) {
    if (waiter.keys.some(isPending)) continue;
    waiters.delete(waiter);
    waiter.resolve();
  }
}

/** Sets the slot order the merge uses and remerges, notifying every key that moved. `adopt` calls it with what the document carries; a test calls it directly. */
export function setSlotOrder(list: string[]): void {
  slotOrder = list.slice();
  transaction(() => {
    const touched = new Set<string>();
    for (const c of contributions.values()) for (const k of Object.keys(c.v)) touched.add(k);
    remerge(touched);
  });
  release();
}

/** What each of `keys` the store holds reads as now. */
function readings(keys: Iterable<string>): Map<string, unknown> {
  const out = new Map<string, unknown>();
  for (const k of keys) if (has(k)) out.set(k, effective(k));
  return out;
}

/** Recomputes the merge and notifies every key in `touched` whose effective value moved from what `before` read it as. */
function remerge(touched: Set<string>, before = readings(touched)): void {
  const next = new Map<string, unknown>();
  const ordered = Array.from(contributions.values()).sort(order);
  for (const c of ordered) {
    for (const [k, value] of Object.entries(c.d ?? {})) next.set(k, value);
  }
  for (const c of ordered) {
    for (const [k, value] of Object.entries(c.v)) next.set(k, value);
  }
  merged = next;
  for (const k of touched) {
    if (!Object.is(before.get(k), effective(k)) || before.has(k) !== has(k)) notify(k);
  }
}

/** What the key holds or undefined when nothing has set it. */
export function get<T>(k: StoreKey<T>): T | undefined {
  return effective(k) as T | undefined;
}

/** Writes the key and notifies its listeners, unless the value is the one already held. The write stands until a segment seeds the key again. */
export function set<T>(k: StoreKey<T>, value: T): void {
  if (has(k) && Object.is(effective(k), value)) return;
  writes.set(k, value);
  notify(k);
}

/** Forgets the key, as though nothing had ever set it. */
export function clear<T>(k: StoreKey<T>): void {
  if (!has(k)) return;
  writes.delete(k);
  derivedValues.delete(k);
  for (const c of contributions.values()) {
    delete c.v[k];
    if (c.d) delete c.d[k];
  }
  merged.delete(k);
  notify(k);
}

/** Forgets every key without telling anyone, which is what a new document calls for: the listeners of the old one are gone with its roots and the derived keys stay registered for the next seed to feed. */
export function reset(): void {
  contributions.clear();
  merged = new Map();
  writes.clear();
  derivedValues.clear();
  release();
}

/** Every key the store holds, for a test or a debugger. */
export function snapshot(): { [key: string]: unknown } {
  const out: { [key: string]: unknown } = {};
  for (const k of merged.keys()) out[k] = effective(k);
  for (const k of derivedValues.keys()) out[k] = effective(k);
  for (const k of writes.keys()) out[k] = effective(k);
  return out;
}

/** Calls `listener` whenever the key changes; the returned function stops it. */
export function subscribe(k: StoreKey<unknown> | string, listener: StoreListener): () => void {
  let set = listeners.get(k);
  if (!set) {
    set = new Set();
    listeners.set(k, set);
  }
  set.add(listener);
  return () => {
    set.delete(listener);
    if (set.size === 0) listeners.delete(k);
  };
}

/** Runs `work` with notifications collapsed: a listener hears once per key however many times it was written. Nested calls defer to the outermost. A `work` that throws still notifies what it wrote, since the writes stay in the store. */
export function transaction(work: () => void): void {
  if (depth > 0) {
    work();
    return;
  }
  const own = new Set<string>();
  depth = 1;
  dirtied = own;
  try {
    work();
  } finally {
    depth = 0;
    dirtied = null;
    for (const k of own) dispatch(k);
  }
}

/** A compute may read the locale and its messages, which the server computes under the request's, so every derived key is computed again when either changes. */
subscribeMessages(() => {
  transaction(() => {
    for (const id of derived.keys()) recompute(id);
  });
});

/** A key computed from others, recomputed whenever one of them or the locale's messages change. */
export function derive<T>(k: StoreKey<T>, sources: StoreKey<unknown>[] | string[], compute: (read: <V>(source: StoreKey<V>) => V | undefined) => T): void {
  derived.set(k, { sources: sources as string[], compute: compute as Derived["compute"] });
  recompute(k);
}

/** Shows `guess` at once, runs `remote` and puts the key back as it was if it fails. What the server settles on arrives with the next payload, so a success leaves the guess in place for revalidation to replace. */
export async function optimistic<T, R>(k: StoreKey<T>, guess: T, remote: () => Promise<R>): Promise<R> {
  const had = has(k);
  const before = effective(k) as T;
  set(k, guess);
  try {
    return await remote();
  } catch (err) {
    if (had) {
      set(k, before);
    } else {
      clear(k);
    }
    throw err;
  }
}

/** Takes what the segments of a response seeded, each contribution replacing the one its segment held before, in one transaction. The server is authoritative for a value: a key a contribution's `v` names loses whatever an island wrote to it. A key only its `d` names keeps the island's write. */
export function contribute(list: Contribution[]): void {
  transaction(() => {
    const touched = new Set<string>();
    const before = new Map<string, unknown>();
    const touch = (k: string) => {
      if (touched.has(k)) return;
      touched.add(k);
      if (has(k)) before.set(k, effective(k));
    };
    for (const c of list) {
      const old = contributions.get(c.k);
      if (old) for (const k of keysOf(old)) touch(k);
      for (const k of Object.keys(c.v)) {
        touch(k);
        writes.delete(k);
      }
      for (const k of Object.keys(c.d ?? {})) touch(k);
      // A promise keeps what its slot last held, under its own key or the one a navigation is replacing at the same path, so a mounted island goes on showing that until the seed lands.
      const before = old ?? Array.from(contributions.values()).find((held) => held.k !== c.k && samePath(held.p, c.p));
      const values = c.w && before ? before.v : c.v;
      const defaults = c.w && before ? before.d : c.d;
      contributions.set(c.k, { k: c.k, p: c.p.slice(), v: { ...values }, ...(defaults && Object.keys(defaults).length > 0 ? { d: { ...defaults } } : {}), ...(c.w ? { w: c.w.slice() } : {}), ...(c.o !== undefined ? { o: c.o } : {}) });
    }
    remerge(touched, before);
  });
  release();
}

/** Every key a contribution holds, a value or a default. */
function keysOf(c: Contribution): string[] {
  return Object.keys(c.v).concat(Object.keys(c.d ?? {}));
}

/** Drops the contribution of every segment not in `segments`, which the navigator calls once a payload's tree is in: a segment leaves and its keys go with it, so a page that seeds nothing does not inherit what the page before it seeded. A contribution a segment's region holds stays while that segment does. The plain contribution `seed()` writes stays. */
export function retain(segments: Iterable<string>): void {
  const keep = new Set(segments);
  keep.add(PLAIN);
  hold((c) => !keep.has(c.k) && !(c.o !== undefined && keep.has(c.o)));
}

/** Takes the contributions of the segments in `segments` and of what their regions hold out of the store in one transaction and returns them: what a page carries while it is held, for `restore` to put back. */
export function take(segments: Iterable<string>): Contribution[] {
  const taking = new Set(segments);
  return hold((c) => taking.has(c.k) || (c.o !== undefined && taking.has(c.o)));
}

function hold(leaves: (c: Contribution) => boolean): Contribution[] {
  const out: Contribution[] = [];
  transaction(() => {
    const touched = new Set<string>();
    for (const [segment, c] of Array.from(contributions)) {
      if (segment === PLAIN || !leaves(c)) continue;
      for (const k of keysOf(c)) touched.add(k);
      contributions.delete(segment);
      out.push(c);
    }
    if (touched.size > 0) remerge(touched);
  });
  release();
  return out;
}

/** Puts back what `take` returned, each contribution unless the store already holds a newer one for its segment, which the payload that brought the page back seeded. */
export function restore(list: Contribution[]): void {
  const back = list.filter((c) => !contributions.has(c.k));
  if (back.length > 0) contribute(back);
}

/** Writes a whole map in one transaction, outside any segment: the plain contribution, patched by each call. The server is authoritative: a seeded key replaces whatever the browser held. */
export function seed(values: { [key: string]: SfValue }): void {
  const held = contributions.get(PLAIN);
  contribute([{ k: PLAIN, p: [], v: { ...(held?.v ?? {}), ...values } }]);
}

interface SeedGlobal {
  __sfSeed?: unknown[];
  __sfSeedApply?: (encoded: unknown) => void;
}

/** Decodes what a seed script or a `__sfStore` call carries: a list of contributions, each value map encoded as the payload encodes values. */
export function decodeContributions(encoded: unknown): Contribution[] {
  if (!Array.isArray(encoded)) return [];
  return encoded.map((item) => {
    const entry = item as { k?: unknown; p?: unknown; v?: unknown; d?: unknown; w?: unknown };
    return {
      k: String(entry.k ?? ""),
      p: Array.isArray(entry.p) ? entry.p.map(String) : [],
      v: (decodeValue((entry.v ?? {}) as SfValue) ?? {}) as { [key: string]: unknown },
      ...(entry.d !== undefined ? { d: (decodeValue(entry.d as SfValue) ?? {}) as { [key: string]: unknown } } : {}),
      ...(Array.isArray(entry.w) ? { w: entry.w.map(String) } : {}),
    };
  });
}

/** A fragment's seed as the store holds it once `script` brought it in. A contribution for a segment the document shows is that segment's. One for a segment it does not show belongs to the segment region the script landed in: it is held under that region's key and the route without its query, so the next fragment of the route swapped in there replaces it. It stays while that segment does. Two placements of one route in one region share the key. */
function placed(list: Contribution[], script: Element): Contribution[] {
  const owner = segmentAround(script);
  if (owner === null) return list;
  return list.map((c) => {
    if (segmentShown(c.k)) return c;
    const q = c.k.indexOf("?");
    return { ...c, k: `${owner}>${q === -1 ? c.k : c.k.slice(0, q)}`, o: owner };
  });
}

/** Every seed script under `root`, the document by default, that nothing has read yet, each marked once it is; then any a streamed resolution left behind before this module loaded. From then on a resolution seeds the store as it arrives. Called on load and again by `boot`, since a document written after this module ran carries a seed nobody has read. Called again after a fragment is swapped in, since a fragment carries the route's seed too. */
export function adopt(root?: ParentNode): void {
  if (typeof document !== "undefined") {
    if (root === undefined) {
      const carried = document.documentElement?.getAttribute("data-sf-slot-order") ?? null;
      let list: string[] = [];
      if (carried !== null) {
        try {
          const parsed = JSON.parse(carried) as unknown;
          if (Array.isArray(parsed)) list = parsed.map(String);
        } catch {
          list = [];
        }
      }
      if (list.length !== slotOrder.length || list.some((name, i) => name !== slotOrder[i])) setSlotOrder(list);
    }
    for (const script of Array.from((root ?? document).querySelectorAll("script[data-sf-store]:not([data-sf-adopted])"))) {
      if (script.textContent) {
        const list = decodeContributions(JSON.parse(script.textContent));
        contribute(script.hasAttribute("data-sf-fragment") ? placed(list, script) : list);
      }
      script.setAttribute("data-sf-adopted", "");
    }
  }
  if (typeof globalThis === "undefined") return;
  const g = globalThis as SeedGlobal;
  const held = g.__sfSeed;
  g.__sfSeedApply = (encoded) => contribute(decodeContributions(encoded));
  if (held) {
    delete g.__sfSeed;
    for (const encoded of held) g.__sfSeedApply(encoded);
  }
}

adopt();
