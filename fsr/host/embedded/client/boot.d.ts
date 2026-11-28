import { SfValue } from "./values.js";
export type Props = {
    [key: string]: SfValue;
};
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
    attrs: {
        [name: string]: string;
    };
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
export declare function registerIsland(moduleId: string, entry: IslandEntry): void;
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
/** Registers an island whose adapter loads when the island is first found, replacing what was registered under `moduleId` as `registerIsland` does. An adapter already loaded is used at once. */
export declare function registerDeferredIsland(moduleId: string, island: DeferredIsland): void;
/** Registers a module the browser imports a function prop from, by the file's path as the build names it, so a module reference `file#export` among an island's props resolves to that export before the island mounts. */
export declare function registerModule(file: string, loader: () => Promise<unknown>): void;
/** Every island registered so far, by module id. */
export declare function registeredIslands(): ReadonlyMap<string, IslandEntry>;
/** The islands registered with an adapter that no scan has loaded yet. */
export declare function deferredIslands(): ReadonlyMap<string, DeferredIsland>;
/** An island marker's props script beside it and the props it holds, decoded and as written. */
export declare function markerProps(marker: Element): {
    script: Element | null;
    props: Props;
    encoded: unknown;
};
/** Says that `mount`'s adapter renders the children of an island it mounts in one tree with that island: every island of its own kind under it, else those `takes` answers true for. A scan then leaves those islands to it and mounts the rest as roots of their own. */
export declare function rendersNested(mount: Mounter, takes?: (el: Element) => boolean): void;
/** Whether the adapter of the island `outer` renders the island `inner` in its own tree. */
export declare function nestsIn(outer: IslandEntry | undefined, inner: IslandEntry | undefined): boolean;
/** Whether `node` is in the markup the island at `root` renders: nothing between them starts markup of another island or of a segment. */
export declare function owns(root: Element, node: Node): boolean;
/** The elements matching `selector` in the markup the island at `root` renders, in document order. */
export declare function owned(root: Element, selector: string): Element[];
/** The region holding `el`'s children: the `<sf-s data-sf-children>` its markup placed them in, else the inert `<template data-sf-children>` the server writes after its markup when its render did not place them. */
export declare function childrenRegion(el: Element): Element | null;
/** Moves what the server wrote inside `from` into `to`, the element a framework made in its place, so a listener or anything else bound to those nodes before the mount stays bound. Nothing moves when `to` is `from`, as it is while hydrating. Nothing moves either when `from` holds nothing any more. A template gives its content. */
export declare function adoptNodes(to: Element, from: ParentNode | null): void;
/** `el`'s children as pieces, null when the server placed none. */
export declare function islandChildren(el: Element): Piece[] | null;
/** Children markup a patch carries, as pieces. */
export declare function piecesOf(html: string): Piece[];
export declare function readPieces(nodes: ArrayLike<Node>): Piece[];
/** The module an entry names, once something has loaded it, else undefined. */
export declare function loadedModule(entry: IslandEntry): unknown;
/** Loads the module an entry names and holds it for `loadedModule`. */
export declare function loadModule(entry: IslandEntry): Promise<unknown>;
/** `html` without the marks a scan and a mount leave on the markers in it, so a copy of live markup is mounted afresh by the next scan. */
export declare function unmarked(html: string): string;
/** Marks an island an adapter rendered in the tree of the one around it as taken and mounted, as a scan and a mount mark one of their own. */
export declare function markRendered(el: Element): void;
/** The mounter for an island whose module defines a custom element: importing the module is the whole mount, since the element the server already wrote upgrades itself once its definition runs. What the island's timing schedules, then, is the import. */
export declare const defineMounter: Mounter;
/** Reports that the island at `el` did not hydrate to the markup the server wrote, as an error naming its module. A mounter calls it for each mismatch its framework finds, since a framework may report only the first one on a page. */
export declare function hydrationMismatch(el: Element, detail?: unknown): void;
/** Whether the server rendered this island's own markup, which is what decides hydrating over mounting. */
export declare function serverRendered(el: Element): boolean;
/** Hears each island mount: its module, whether it failed and the milliseconds from the moment it was due to mount until it mounted. The time includes waiting behind earlier islands. */
export type MountListener = (moduleId: string, ms: number, failed: boolean) => void;
/** Calls `listener` after every island mount from now on. Returns what stops it. */
export declare function onIslandMount(listener: MountListener): () => void;
/** Ends every island under `root`, `root` itself included when it is a marker, before the caller takes those nodes out of the document: a mount still waiting on its timing is called off, one whose loader is in flight mounts nothing when it lands and a mounted one is handed to its entry's `unmount`, nested islands before the island around them. What was mounted there is forgotten, so `islandState` answers null and `patchIsland` false. Call it on every node removed by anything other than a mounted root's own render, since a root left in a detached element keeps running: its effects never clean up and whatever they hold stays held. */
export declare function discard(root: ParentNode): void;
/** Readies every island under `root` for a stay outside the document that may end with the nodes put back. A mounted island whose entry pauses is paused and kept. So is a server island, which runs nothing in the browser. Any other island whose entry has an `unmount` is ended as `discard` ends it and its marker unmarked, so a later morph replaces it and a scan mounts it afresh; a mount still waiting on its timing the same. An island with no `unmount`, a custom element's, stays as it is: the browser disconnects the element and connects it again when the nodes come back. */
export declare function release(root: ParentNode): void;
/** Shows again every island under `root` that `release` paused, now that its nodes are back in the document. Settles once each adapter that says when has shown its island. */
export declare function resume(root: ParentNode): Promise<void>;
/** The props an island last took, the regions the last payload described inside it and the markup it gave the island's children, for an adapter placing its nested islands and its children. Null when nothing is mounted at `el`. */
export declare function islandState(el: Element): {
    props: Props;
    regions: unknown;
    children: string | null;
    markup: {
        [n: string]: string;
    } | null;
} | null;
/** Re-renders the island mounted at `el` with `props`, in place, keeping its DOM and its state. `regions` is what the payload behind this patch says about the islands inside it and `children` the markup it gives the island's children region, both read back by the adapter through `islandState`. `encoded` is `props` as the server encoded them, which a server island hands back in place of encoding `props` again. False when nothing is mounted there or the island's entry has no patcher. */
export declare function patchIsland(el: Element, props: Props, regions?: unknown, children?: string | null, encoded?: unknown, markup?: {
    [n: string]: string;
} | null): Promise<boolean>;
/** How a marker a navigation keeps takes the new markup. `patched` hands a running island its props. `morphed` applies the server's change, since nothing mounted over a definition's markup and that markup stays the server's. `replaced` puts the new marker in, since an island with no patcher cannot take props and one whose timing has not fired holds the old ones and no state worth keeping. */
export declare function keptBy(el: Element): "patched" | "morphed" | "replaced";
/** Settles when an island's timing fires: at once on load, once its element is in view or once the main thread is idle. */
export declare function timingFired(when: MountTiming, find: () => Element | null): Promise<void>;
/** Whether the island named `name`, by its region key or else its id, is mounted in the document. */
export declare function mountedIsland(name: string): boolean;
/** Ends the island named `name` (its region key or else its id) and mounts it again afresh. */
export declare function remount(name: string): void;
/** Mounts every unmounted island marker under `root`, honoring each island's timing: the `data-sf-when` of the region a page or layout placed it in, else the registry's. An island with placed content whose place has not arrived waits while a streamed slot is still pending, which is the only way the place can still come. Once nothing can bring it, the content is dropped and the island mounts afresh, since a framework cannot hydrate content it finds nowhere. Idempotent. */
export declare function scan(root: ParentNode): void;
/** Imports an entry module once and rescans, so the islands it registers mount. Call it before the scan that will miss them, so a miss is not reported while its registration is in flight. */
export declare function loadEntry(src: string): void;
/** Scans the document and keeps scanning as streamed slots fill in. Calling it again scans again without listening twice. */
export declare function boot(): void;
/** Brings the owned stylesheets to exactly `hrefs`: `addStyles`, then `pruneStyles` once the new ones are in. */
export declare function applyStyles(hrefs: string[], timeout?: number): Promise<void>;
/** Adds each of `hrefs` the document does not hold yet, after everything else so their rules still win. Resolves when the new ones have loaded or after `timeout` so a href that never answers cannot hold a navigation open. */
export declare function addStyles(hrefs: string[], timeout?: number): Promise<void>;
/** Takes away each owned stylesheet `hrefs` does not name. A navigation runs it after the swap, so the page leaving keeps its styles for as long as it shows, a view transition's snapshot of it included. */
export declare function pruneStyles(hrefs: string[]): void;
