interface Bridge {
  call(method: string, args: unknown): Promise<unknown>;
  onOpenFiles?(listener: (paths: string[]) => void): () => void;
  onMenu?(listener: (id: string) => void): () => void;
}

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
export function isDesktop(): boolean {
  return Boolean((globalThis as { __sfDesktop?: Bridge }).__sfDesktop);
}

function call(method: string, args: unknown): Promise<unknown> {
  const held = (globalThis as { __sfDesktop?: Bridge }).__sfDesktop;
  if (!held) return Promise.reject(new Error(`${method} runs only in an fsr --desktop window`));
  return held.call(method, args);
}

/** The system's open dialog: the chosen paths, `null` when the user cancels. */
export async function openFile(options: OpenFileOptions = {}): Promise<string[] | null> {
  return (await call("openFile", options)) as string[] | null;
}

/** Opens an `http`, `https` or `mailto` link in the system's browser or mail app. */
export async function openExternal(url: string): Promise<void> {
  await call("openExternal", { url });
}

/** The system's folder dialog: the chosen folder's absolute path, `null` when the user cancels. */
export async function openFolder(options: OpenFolderOptions = {}): Promise<string | null> {
  return (await call("openFolder", options)) as string | null;
}

/** The folders `openFolder` was asked to remember, in the order they were chosen. */
export async function allowedFolders(): Promise<string[]> {
  return (await call("allowedFolders", {})) as string[];
}

/** Stops remembering `path`: `false` when it was not remembered. */
export async function forgetFolder(path: string): Promise<boolean> {
  return (await call("forgetFolder", { path })) as boolean;
}

/** The system's save dialog: the absolute path the user chose, `null` when they cancel. Nothing is written. */
export async function saveFile(options: SaveFileOptions = {}): Promise<string | null> {
  return (await call("saveFile", options)) as string | null;
}

/** Opens the system's file manager on the folder holding `path`, or on `path` when it is a folder. */
export async function showInFolder(path: string): Promise<void> {
  await call("showInFolder", { path });
}

/**
 * Hands `listener` the absolute paths of the files the system opens with the app: named at launch, chosen with Open With, dropped on its Dock icon or double-clicked in Finder.
 * Files that arrived before the page listened are handed over at once, and each file reaches one page once.
 * Returns the function that stops listening. Outside a desktop window it never calls `listener`.
 */
export function onOpenFiles(listener: (paths: string[]) => void): () => void {
  const held = (globalThis as { __sfDesktop?: Bridge }).__sfDesktop;
  if (!held || !held.onOpenFiles) return () => {};
  return held.onOpenFiles(listener);
}

/**
 * Puts the page's own menus in the menu bar, in place of those it set before; an empty list removes them.
 * The window refuses a shortcut it cannot read and an id used by two items.
 * Call it again to change a label, an enabled state or a list such as recent files.
 */
export async function setMenus(menus: Menu[]): Promise<void> {
  await call("setMenus", { menus });
}

/**
 * Hands `listener` the id of each of the page's menu items the user chooses.
 * Returns the function that stops listening. Outside a desktop window it never calls `listener`.
 */
export function onMenu(listener: (id: string) => void): () => void {
  const held = (globalThis as { __sfDesktop?: Bridge }).__sfDesktop;
  if (!held || !held.onMenu) return () => {};
  return held.onMenu(listener);
}
