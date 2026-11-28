export function isDesktop() {
    return Boolean(globalThis.__sfDesktop);
}
function call(method, args) {
    const held = globalThis.__sfDesktop;
    if (!held) return Promise.reject(new Error(`${method} runs only in an fsr --desktop window`));
    return held.call(method, args);
}
export async function openFile(options = {}) {
    return await call("openFile", options);
}
export async function openExternal(url) {
    await call("openExternal", {
        url
    });
}
export async function openFolder(options = {}) {
    return await call("openFolder", options);
}
export async function allowedFolders() {
    return await call("allowedFolders", {});
}
export async function forgetFolder(path) {
    return await call("forgetFolder", {
        path
    });
}
export async function saveFile(options = {}) {
    return await call("saveFile", options);
}
export async function showInFolder(path) {
    await call("showInFolder", {
        path
    });
}
export function onOpenFiles(listener) {
    const held = globalThis.__sfDesktop;
    if (!held || !held.onOpenFiles) return ()=>{};
    return held.onOpenFiles(listener);
}
export async function setMenus(menus) {
    await call("setMenus", {
        menus
    });
}
export function onMenu(listener) {
    const held = globalThis.__sfDesktop;
    if (!held || !held.onMenu) return ()=>{};
    return held.onMenu(listener);
}
//# sourceMappingURL=desktop.js.map
