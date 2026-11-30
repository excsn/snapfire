import { type StoreKey } from "./store.js";
/** Whether the browser reports a connection, kept current from its `online` and `offline` events. */
export declare const online: StoreKey<boolean>;
/** True once a newer build's worker has taken over this page; the next full page load is that build. */
export declare const updateReady: StoreKey<boolean>;
/** True while the browser holds an install offer `promptInstall` can show: the site itself, or the Play app `[pwa] related` names when `prefer_related` is set. Chrome makes the offer; Safari makes none. */
export declare const installable: StoreKey<boolean>;
/** Shows the install offer the browser holds and answers what the visitor chose: `"accepted"`, `"dismissed"` or `null` when there is no offer. The browser shows an offer once, so `installable` is false afterwards. Call it from a click. */
export declare function promptInstall(): Promise<"accepted" | "dismissed" | null>;
/** Keeps `online` current, holds the browser's install offer for `promptInstall` and registers the worker `<meta name="sf:worker">` names, which the host writes outside development under `[pwa]`. When a newer worker takes over a page an older one served, sets `updateReady` and raises `sf:update-ready` on the document. `boot` calls it. */
export declare function enablePwa(): void;
