import { key, set, type StoreKey } from "./store.js";

/** Whether the browser reports a connection, kept current from its `online` and `offline` events. */
export const online: StoreKey<boolean> = key<boolean>("sf/online");

/** True once a newer build's worker has taken over this page; the next full page load is that build. */
export const updateReady: StoreKey<boolean> = key<boolean>("sf/update-ready");

/** True while `promptInstall` can install: the browser has the install API (`navigator.install`), or it holds an install offer, the site itself or the Play app `[pwa] related` names when `prefer_related` is set. Chrome and Edge have the API from 158; Chrome on Android makes the offer; Safari has neither. */
export const installable: StoreKey<boolean> = key<boolean>("sf/installable");

/** Another app to install: its manifest's URL and, when the manifest names no `id`, the id the browser computes for it, its `start_url`. */
export interface InstallTarget {
  manifest: string;
  manifestId?: string;
}

type InstallApi = (target?: InstallTarget) => Promise<unknown>;

/** The browser's install API, where it has one. */
function installApi(): InstallApi | undefined {
  const nav = globalThis.navigator as (Navigator & { install?: InstallApi }) | undefined;
  return typeof nav?.install === "function" ? nav.install.bind(nav) : undefined;
}

/** Whether `[pwa] prefer_related` asks for the store app the held offer names over installing the site. */
function prefersRelated(): boolean {
  return typeof document !== "undefined" && document.querySelector('meta[name="sf:prefer-related"]') !== null;
}

interface InstallOffer extends Event {
  prompt(): Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed" }>;
}

let held: InstallOffer | null = null;

/** Installs this app, or the one `target` names, and answers what the visitor chose: `"accepted"` or `"dismissed"`. `null` when nothing here can install. Call it from a click.
 *
 * It shows the offer the browser holds when `[pwa] prefer_related` asks for the store app, else uses the install API where the browser has it, else shows the held offer. A held offer is shown once. Any failure other than the visitor cancelling rejects with the browser's own error: a manifest that does not load or whose `id` differs from `target.manifestId` (`DataError`), a call outside a click (`NotAllowedError`). */
export async function promptInstall(target?: InstallTarget): Promise<"accepted" | "dismissed" | null> {
  const api = installApi();
  if (held !== null && (target === undefined && (prefersRelated() || api === undefined))) return showOffer();
  if (api === undefined) return null;
  try {
    await (target === undefined ? api() : api(target));
    return "accepted";
  } catch (error: unknown) {
    if ((error as { name?: string } | null)?.name === "AbortError") return "dismissed";
    throw error;
  }
}

async function showOffer(): Promise<"accepted" | "dismissed"> {
  const offer = held as InstallOffer;
  held = null;
  set(installable, installApi() !== undefined);
  await offer.prompt();
  return (await offer.userChoice).outcome;
}

const watched = new WeakSet<Document>();

/** Keeps `online` current, holds the browser's install offer for `promptInstall` and registers the worker `<meta name="sf:worker">` names, which the host writes outside development under `[pwa]`. When a newer worker takes over a page an older one served, sets `updateReady` and raises `sf:update-ready` on the document. `boot` calls it. */
export function enablePwa(): void {
  if (typeof document === "undefined" || watched.has(document)) return;
  watched.add(document);
  const nav = globalThis.navigator as Navigator | undefined;
  set(online, nav?.onLine ?? true);
  globalThis.addEventListener?.("online", () => set(online, true));
  globalThis.addEventListener?.("offline", () => set(online, false));
  set(installable, held !== null || installApi() !== undefined);
  globalThis.addEventListener?.("beforeinstallprompt", (event: Event) => {
    event.preventDefault();
    held = event as InstallOffer;
    set(installable, true);
  });
  globalThis.addEventListener?.("appinstalled", () => {
    held = null;
    set(installable, installApi() !== undefined);
  });
  const src = document.querySelector('meta[name="sf:worker"]')?.getAttribute("content");
  if (!src || nav === undefined || !("serviceWorker" in nav)) return;
  const served = nav.serviceWorker.controller !== null;
  nav.serviceWorker.addEventListener("controllerchange", () => {
    if (!served) return;
    set(updateReady, true);
    document.dispatchEvent(new CustomEvent("sf:update-ready"));
  });
  nav.serviceWorker.register(src, { scope: "/" }).catch((error: unknown) => console.warn("fsr: the service worker did not register", error));
}
