import { key, set } from "./store.js";
export const online = key("sf/online");
export const updateReady = key("sf/update-ready");
export const installable = key("sf/installable");
function installApi() {
    const nav = globalThis.navigator;
    return typeof nav?.install === "function" ? nav.install.bind(nav) : undefined;
}
function prefersRelated() {
    return typeof document !== "undefined" && document.querySelector('meta[name="sf:prefer-related"]') !== null;
}
let held = null;
export async function promptInstall(target) {
    const api = installApi();
    if (held !== null && target === undefined && (prefersRelated() || api === undefined)) return showOffer();
    if (api === undefined) return null;
    try {
        await (target === undefined ? api() : api(target));
        return "accepted";
    } catch (error) {
        if (error?.name === "AbortError") return "dismissed";
        throw error;
    }
}
async function showOffer() {
    const offer = held;
    held = null;
    set(installable, installApi() !== undefined);
    await offer.prompt();
    return (await offer.userChoice).outcome;
}
const watched = new WeakSet();
export function enablePwa() {
    if (typeof document === "undefined" || watched.has(document)) return;
    watched.add(document);
    const nav = globalThis.navigator;
    set(online, nav?.onLine ?? true);
    globalThis.addEventListener?.("online", ()=>set(online, true));
    globalThis.addEventListener?.("offline", ()=>set(online, false));
    set(installable, held !== null || installApi() !== undefined);
    globalThis.addEventListener?.("beforeinstallprompt", (event)=>{
        event.preventDefault();
        held = event;
        set(installable, true);
    });
    globalThis.addEventListener?.("appinstalled", ()=>{
        held = null;
        set(installable, installApi() !== undefined);
    });
    const src = document.querySelector('meta[name="sf:worker"]')?.getAttribute("content");
    if (!src || nav === undefined || !("serviceWorker" in nav)) return;
    const served = nav.serviceWorker.controller !== null;
    nav.serviceWorker.addEventListener("controllerchange", ()=>{
        if (!served) return;
        set(updateReady, true);
        document.dispatchEvent(new CustomEvent("sf:update-ready"));
    });
    nav.serviceWorker.register(src, {
        scope: "/"
    }).catch((error)=>console.warn("fsr: the service worker did not register", error));
}
//# sourceMappingURL=pwa.js.map
