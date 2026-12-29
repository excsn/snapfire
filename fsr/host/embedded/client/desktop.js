export function isDesktop() {
    return Boolean(globalThis.__sfDesktop);
}
function call(method, args) {
    const held = globalThis.__sfDesktop;
    if (!held) return Promise.reject(new Error(`${method} runs only in an fsr --desktop window`));
    return held.call(method, args);
}
export async function pathAccess(path) {
    return await call("pathAccess", {
        path
    });
}
export async function pathWithAccess(path, options = {}) {
    return await call("pathWithAccess", {
        path,
        reason: options.reason
    });
}
export function onAccessWait(listener) {
    const held = globalThis.__sfDesktop;
    if (!held || !held.onAccessWait) return ()=>{};
    return held.onAccessWait(listener);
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
export async function agentPort() {
    return await call("agentPort", {});
}
export async function setAgentPort(on) {
    return await call("setAgentPort", {
        on
    });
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
export async function share(paths) {
    return await call("share", {
        paths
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
export function replaceRole(menus, role, item) {
    const swap = (items)=>items.map((each)=>"role" in each && each.role === role ? item : "items" in each ? {
                ...each,
                items: swap(each.items)
            } : each);
    return menus.map((menu)=>({
            ...menu,
            items: swap(menu.items)
        }));
}
export function onMenu(listener) {
    const held = globalThis.__sfDesktop;
    if (!held || !held.onMenu) return ()=>{};
    return held.onMenu(listener);
}
export function helpLinks(links) {
    return [
        {
            id: "help:support",
            label: links.labels?.support ?? `${links.app} Support`,
            url: links.support
        },
        {
            id: "help:email",
            label: links.labels?.email ?? "Email Support…",
            url: `mailto:${links.email}`
        },
        {
            id: "help:privacy",
            label: links.labels?.privacy ?? "Privacy Policy",
            url: links.privacy
        }
    ];
}
export function helpMenu(links, options = {}) {
    const book = options.book ? [
        {
            role: "help"
        },
        {
            separator: true
        }
    ] : [];
    const own = options.items?.length ? [
        ...options.items,
        {
            separator: true
        }
    ] : [];
    const support = helpLinks(links).map(({ id, label })=>({
            id,
            label
        }));
    return {
        title: links.labels?.title ?? "Help",
        role: "help",
        items: [
            ...book,
            ...own,
            ...support
        ]
    };
}
export function openLink(url) {
    if (isDesktop()) void openExternal(url);
    else globalThis.open?.(url, "_blank", "noopener");
}
export function onHelpLinks(links) {
    const items = helpLinks(links);
    return onMenu((id)=>{
        const item = items.find((i)=>i.id === id);
        if (item) openLink(item.url);
    });
}
export function installHelpMenu(links, options = {}) {
    if (!isDesktop()) return ()=>{};
    const about = options.about;
    void defaultMenus().then((bar)=>setMenus([
            ...about ? replaceRole(bar, "about", about) : bar,
            helpMenu(links, options)
        ]));
    return onHelpLinks(links);
}
//# sourceMappingURL=desktop.js.map
