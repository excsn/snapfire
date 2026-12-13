import { type StoreKey } from "./store.js";
/** Whether the browser reports a connection, kept current from its `online` and `offline` events. */
export declare const online: StoreKey<boolean>;
/** True once a newer build's worker has taken over this page; the next full page load is that build. */
export declare const updateReady: StoreKey<boolean>;
/** True while `promptInstall` can install: the browser has the install API (`navigator.install`), or it holds an install offer, the site itself or the Play app `[pwa] related` names when `prefer_related` is set. Chrome and Edge have the API from 158; Chrome on Android makes the offer; Safari has neither. */
export declare const installable: StoreKey<boolean>;
/** Another app to install: its manifest's URL and, when the manifest names no `id`, the id the browser computes for it, its `start_url`. */
export interface InstallTarget {
    manifest: string;
    manifestId?: string;
}
/** Installs this app, or the one `target` names, and answers what the visitor chose: `"accepted"` or `"dismissed"`. `null` when nothing here can install. Call it from a click.
 *
 * It shows the offer the browser holds when `[pwa] prefer_related` asks for the store app, else uses the install API where the browser has it, else shows the held offer. A held offer is shown once. Any failure other than the visitor cancelling rejects with the browser's own error: a manifest that does not load or whose `id` differs from `target.manifestId` (`DataError`), a call outside a click (`NotAllowedError`). */
export declare function promptInstall(target?: InstallTarget): Promise<"accepted" | "dismissed" | null>;
/** Keeps `online` current, holds the browser's install offer for `promptInstall` and registers the worker `<meta name="sf:worker">` names, which the host writes outside development under `[pwa]`. When a newer worker takes over a page an older one served, sets `updateReady` and raises `sf:update-ready` on the document. `boot` calls it. */
export declare function enablePwa(): void;
