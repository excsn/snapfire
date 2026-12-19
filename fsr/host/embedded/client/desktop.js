export function isDesktop() {
    return Boolean(globalThis.__sfDesktop);
}
function call(method, args) {
    const held = globalThis.__sfDesktop;
    if (!held) return Promise.reject(new Error(`${method} runs only in an fsr --desktop window`));
    return held.call(method, args);
}
export async function openFile(options = {}) {
    const { remember: keep, ...asked } = options;
    const paths = await call("openFile", asked);
    if (keep && paths) await remember(paths);
    return paths;
}
export async function remember(paths) {
    await call("remember", {
        paths
    });
}
export async function rememberedFiles() {
    return await call("rememberedFiles", {});
}
export async function requestAccess(paths, options = {}) {
    return await call("requestAccess", {
        paths,
        reason: options.reason
    });
}
export async function isSandboxed() {
    return await call("isSandboxed", {});
}
export async function copyText(text) {
    await call("copyText", {
        text
    });
}
export async function showCommands(panel) {
    return await call("showCommands", panel);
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
    const { remember: keep, ...asked } = options;
    const path = await call("saveFile", asked);
    if (keep && path) await call("remember", {
        paths: [
            path
        ],
        create: true
    });
    return path;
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
export async function defaultMenus() {
    return await call("defaultMenus", {});
}
export function onMenu(listener) {
    const held = globalThis.__sfDesktop;
    if (!held || !held.onMenu) return ()=>{};
    return held.onMenu(listener);
}
//# sourceMappingURL=desktop.js.map
