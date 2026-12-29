/** An item of the page's own menu. A click hands `id` to every `onMenu` listener. `shortcut` is in the menu bar's syntax, such as `CmdOrCtrl+S`, `CmdOrCtrl+Shift+N` or `F1`. */
export interface MenuAction {
    id: string;
    label: string;
    shortcut?: string;
    enabled?: boolean;
}
export interface MenuSeparator {
    separator: true;
}
export interface Submenu {
    label: string;
    items: MenuItem[];
}
/** A standard item the window answers itself. `agents` is the AI client setup panel, left out of an app with no tools. `help` opens the help book `[desktop] help` packages. */
export type StandardRole = "about" | "agents" | "quit" | "undo" | "redo" | "cut" | "copy" | "paste" | "selectAll" | "back" | "forward" | "reload" | "minimize" | "zoom" | "fullscreen" | "hide" | "hideOthers" | "showAll" | "bringAllToFront" | "closeWindow" | "services" | "help";
export interface MenuStandard {
    role: StandardRole;
}
export type MenuItem = MenuAction | MenuSeparator | Submenu | MenuStandard;
/** One menu of the bar. `role` "help" marks the Help menu, which gets the system's search field. `role` "window" marks the Window menu. */
export interface Menu {
    title: string;
    role?: "help" | "window";
    items: MenuItem[];
}
/** A filter in the open dialog: its label and the extensions it shows, without the dot. */
export interface FileFilter {
    name: string;
    extensions: string[];
}
export interface OpenFileOptions {
    multiple?: boolean;
    filters?: FileFilter[];
    /** Keep each chosen file readable on later launches, as `remember` does. */
    remember?: boolean;
}
export interface OpenFolderOptions {
    title?: string;
    directory?: string;
    /** Keep the chosen folder readable on later launches, by this window and by the app's binary when an AI client starts it. */
    remember?: boolean;
}
export interface SaveFileOptions {
    name?: string;
    directory?: string;
    filters?: FileFilter[];
    /** Keep the chosen file readable on later launches. An empty file is written where none was, so it can be kept. */
    remember?: boolean;
}
/** Which of the paths `requestAccess` was given the app can read, each list in the order given. */
export interface Access {
    granted: string[];
    /** Refused to the app: their folder was not chosen. */
    missing: string[];
    /** Nothing is at the path. */
    absent: string[];
}
/** Whether the page is in an `fsr --desktop` window, where the calls below answer. Always false on the server. */
export declare function isDesktop(): boolean;
/** Whether the app can use a path now and the folder it would ask for. `folder` is `null` for a usable path and for one whose folder is never asked for: the home folder, a volume or the root. */
export interface PathAccess {
    usable: boolean;
    folder: string | null;
}
/** What `pathWithAccess` would do for `path`, with nothing asked: for a line under a path field that says access will be asked for. */
export declare function pathAccess(path: string): Promise<PathAccess>;
/**
 * The path to use for `path`, a file or a folder the page is about to hand an action. Call it before the action and pass what it resolves.
 * A path the app can use already resolves as it is, with no dialog. For any other the folder dialog opens at its folder with `reason` as its message. The folder chosen is kept.
 * Choosing that folder or one above it resolves `path`. Choosing another folder resolves the same file name inside it. Closing the dialog resolves `null`.
 * Rejects for a path directly in the home folder, a volume or the root, which is never asked for.
 */
export declare function pathWithAccess(path: string, options?: {
    reason?: string;
}): Promise<string | null>;
/** What the window says of a folder chooser it shows without the page asking: when an AI client calls `folders_request` and when an action calls a native with a path the app cannot reach. */
export interface AccessWait {
    /** True from before the chooser shows until the person answers it. */
    waiting: boolean;
    /** The folders asked for. */
    folders: string[];
    /** The paths that need them. Empty when the asker named none. */
    paths: string[];
    /** The reason an AI client gave, `null` with none. */
    reason: string | null;
    /** The folders the person chose, once they answered. Empty when they chose none. */
    chosen: string[];
}
/**
 * Hands `listener` each wait the window starts and ends: once before the chooser shows with `waiting` true and once after it closes with what was chosen.
 * A page that listens shows the wait itself, such as beside a path field. With no listener the window shows a notice of its own until the person answers.
 * Returns the function that stops listening. Outside a desktop window it never calls `listener`.
 */
export declare function onAccessWait(listener: (wait: AccessWait) => void): () => void;
/** The system's open dialog: the chosen paths, `null` when the user cancels. */
export declare function openFile(options?: OpenFileOptions): Promise<string[] | null>;
/** Keeps each of `paths`, files or folders the app can read now, readable on later launches: by this window and by the app's binary when an AI client starts it. A file the system opened with the app, which `onOpenFiles` hands over, is kept this way. */
export declare function remember(paths: string[]): Promise<void>;
/** The files `remember` kept, in the order they were kept. */
export declare function rememberedFiles(): Promise<string[]>;
/**
 * Makes `paths` readable where the app cannot read them yet, such as the files a project names.
 * Opens the folder dialog once for the folder holding each group of them, with `reason` as its message. Each folder the user chooses is kept.
 * Answers which paths the app can read afterwards. A path directly in the home folder, a volume or the root is never asked for.
 */
export declare function requestAccess(paths: string[], options?: {
    reason?: string;
}): Promise<Access>;
/** One command of a `showCommands` panel: the label of its button and the text the button copies. */
export interface Copyable {
    label: string;
    text: string;
}
/** A panel with a title, some text and commands the user copies with a button each. The first command is shown in a monospaced box under the text. */
export interface CommandsPanel {
    title: string;
    text?: string;
    commands: Copyable[];
}
/** Whether the app runs in the macOS App Sandbox, where it reads only the folders listed in `[desktop] folders` and what the user chose. */
export declare function isSandboxed(): Promise<boolean>;
/** The port an AI client reaches the open window's tools on. `url` is where MCP answers, `token` is the bearer token a client sends and `on` is whether the app is listening. */
export interface AgentPort {
    url: string;
    token: string;
    on: boolean;
}
/** The app's AI client port, `null` for an app without `[tools] http`. */
export declare function agentPort(): Promise<AgentPort | null>;
/** Opens or closes the AI client port and keeps the choice for later launches. Answers the port as it is left. */
export declare function setAgentPort(on: boolean): Promise<AgentPort>;
/** Puts `text` on the system clipboard. */
export declare function copyText(text: string): Promise<void>;
/** Shows `panel` and copies the command whose button the user pressed: its index, `null` when the user closed the panel. The application menu's AI agents panel is one of these. */
export declare function showCommands(panel: CommandsPanel): Promise<number | null>;
/** Opens an `http`, `https` or `mailto` link in the system's browser or mail app. */
export declare function openExternal(url: string): Promise<void>;
/** The system's folder dialog: the chosen folder's absolute path, `null` when the user cancels. */
export declare function openFolder(options?: OpenFolderOptions): Promise<string | null>;
/** The folders `openFolder` was asked to remember, in the order they were chosen. */
export declare function allowedFolders(): Promise<string[]>;
/** Stops remembering `path`, a folder or a file: `false` when it was not remembered. */
export declare function forgetFolder(path: string): Promise<boolean>;
/** The system's save dialog: the absolute path the user chose, `null` when they cancel. Nothing is written unless `remember` is set. */
export declare function saveFile(options?: SaveFileOptions): Promise<string | null>;
/** Opens the system's file manager on the folder holding `path`, or on `path` when it is a folder. */
export declare function showInFolder(path: string): Promise<void>;
/** Shows the system's share sheet for the files and folders at `paths`, each an absolute path the app can read. Resolves to whether the user chose a service, once they have chosen one or closed the sheet. */
export declare function share(paths: string[]): Promise<boolean>;
/**
 * Hands `listener` the absolute paths of the files the system opens with the app: named at launch, chosen with Open With, dropped on its Dock icon or double-clicked in Finder.
 * Files that arrived before the page listened are handed over at once, and each file reaches one page once.
 * Returns the function that stops listening. Outside a desktop window it never calls `listener`.
 */
export declare function onOpenFiles(listener: (paths: string[]) => void): () => void;
/**
 * Sets the whole menu bar to `menus`, in that order. An empty list puts back the default bar.
 * The window refuses a shortcut it cannot read, an id used by two items and a role it does not know.
 * Call it again to change a label, an enabled state or a list such as recent files.
 */
export declare function setMenus(menus: Menu[]): Promise<void>;
/** The default bar, the application's menu, Edit and History, in the form `setMenus` takes, to build on. */
export declare function defaultMenus(): Promise<Menu[]>;
/** `menus` with every standard `role` item swapped for `item`, such as the app's own About in place of the system's. Submenus included. */
export declare function replaceRole(menus: Menu[], role: StandardRole, item: MenuItem): Menu[];
/**
 * Hands `listener` the id of each of the page's menu items the user chooses.
 * Returns the function that stops listening. Outside a desktop window it never calls `listener`.
 */
export declare function onMenu(listener: (id: string) => void): () => void;
/** Where an app's users get help. `labels` replaces the menu's English labels, for a translated menu. */
export interface HelpLinks {
    app: string;
    support: string;
    email: string;
    privacy: string;
    labels?: {
        title?: string;
        support?: string;
        email?: string;
        privacy?: string;
    };
}
/** One support link of the Help menu: its menu id, its label and the page or mail it opens. */
export interface HelpLink {
    id: string;
    label: string;
    url: string;
}
/** The support page, the support address and the privacy policy, as the Help menu lists them. */
export declare function helpLinks(links: HelpLinks): HelpLink[];
/** The Help menu: the help book when `book` is set, then `items`, then the support links. */
export declare function helpMenu(links: HelpLinks, options?: {
    book?: boolean;
    items?: MenuItem[];
}): Menu;
/** Opens `url` in the system's browser or mail app in a desktop window, in a new tab in a browser. */
export declare function openLink(url: string): void;
/** Opens each support link of `links` when its Help menu item is chosen. Returns the function that stops listening. */
export declare function onHelpLinks(links: HelpLinks): () => void;
/**
 * Sets the menu bar to the default bar with the Help menu last and opens each support link when it is chosen.
 * `about` takes the place of the system's About, for an app with an About of its own.
 * An app that sets its own bar uses `helpMenu` and `onHelpLinks` instead. Returns the function that stops listening.
 */
export declare function installHelpMenu(links: HelpLinks, options?: {
    book?: boolean;
    about?: MenuItem;
}): () => void;
