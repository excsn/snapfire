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
export type MenuItem = MenuAction | MenuSeparator | Submenu;
/** A menu the page adds to the menu bar, between the application's menu and Edit. */
export interface Menu {
    title: string;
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
}
/** Whether the page is in an `fsr --desktop` window, where the calls below answer. Always false on the server. */
export declare function isDesktop(): boolean;
/** The system's open dialog: the chosen paths, `null` when the user cancels. */
export declare function openFile(options?: OpenFileOptions): Promise<string[] | null>;
/** Opens an `http`, `https` or `mailto` link in the system's browser or mail app. */
export declare function openExternal(url: string): Promise<void>;
/** The system's folder dialog: the chosen folder's absolute path, `null` when the user cancels. */
export declare function openFolder(options?: OpenFolderOptions): Promise<string | null>;
/** The folders `openFolder` was asked to remember, in the order they were chosen. */
export declare function allowedFolders(): Promise<string[]>;
/** Stops remembering `path`: `false` when it was not remembered. */
export declare function forgetFolder(path: string): Promise<boolean>;
/** The system's save dialog: the absolute path the user chose, `null` when they cancel. Nothing is written. */
export declare function saveFile(options?: SaveFileOptions): Promise<string | null>;
/** Opens the system's file manager on the folder holding `path`, or on `path` when it is a folder. */
export declare function showInFolder(path: string): Promise<void>;
/**
 * Hands `listener` the absolute paths of the files the system opens with the app: named at launch, chosen with Open With, dropped on its Dock icon or double-clicked in Finder.
 * Files that arrived before the page listened are handed over at once, and each file reaches one page once.
 * Returns the function that stops listening. Outside a desktop window it never calls `listener`.
 */
export declare function onOpenFiles(listener: (paths: string[]) => void): () => void;
/**
 * Puts the page's own menus in the menu bar, in place of those it set before; an empty list removes them.
 * The window refuses a shortcut it cannot read and an id used by two items.
 * Call it again to change a label, an enabled state or a list such as recent files.
 */
export declare function setMenus(menus: Menu[]): Promise<void>;
/**
 * Hands `listener` the id of each of the page's menu items the user chooses.
 * Returns the function that stops listening. Outside a desktop window it never calls `listener`.
 */
export declare function onMenu(listener: (id: string) => void): () => void;
