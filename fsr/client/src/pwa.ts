import { key, set, type StoreKey } from "./store.js";

/** Whether the browser reports a connection, kept current from its `online` and `offline` events. */
export const online: StoreKey<boolean> = key<boolean>("sf/online");

/** True once a newer build's worker has taken over this page; the next full page load is that build. */
export const updateReady: StoreKey<boolean> = key<boolean>("sf/update-ready");

/** True while the browser holds an install offer `promptInstall` can show: the site itself, or the Play app `[pwa] related` names when `prefer_related` is set. Chrome makes the offer; Safari makes none. */
export const installable: StoreKey<boolean> = key<boolean>("sf/installable");

interface InstallOffer extends Event {
  prompt(): Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed" }>;
}

let held: InstallOffer | null = null;

/** Shows the install offer the browser holds and answers what the visitor chose: `"accepted"`, `"dismissed"` or `null` when there is no offer. The browser shows an offer once, so `installable` is false afterwards. Call it from a click. */
export async function promptInstall(): Promise<"accepted" | "dismissed" | null> {
  const offer = held;
  if (offer === null) return null;
  held = null;
  set(installable, false);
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
  set(installable, held !== null);
  globalThis.addEventListener?.("beforeinstallprompt", (event: Event) => {
    event.preventDefault();
    held = event as InstallOffer;
    set(installable, true);
  });
  globalThis.addEventListener?.("appinstalled", () => {
    held = null;
    set(installable, false);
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
