/** The document's locale, as the application spells it: read from `<html data-sf-locale>` at boot, replaced by the `L` row of every payload a navigation applies. */

import type { Message } from "./message.js";

type LocaleListener = (tag: string) => void;

let current = "";
/** The tags `<html data-sf-locales>` lists. Null when the document lists none, which is an application with one locale. */
let listed: readonly string[] | null = null;
let alone: readonly string[] = [];
const listeners = new Set<LocaleListener>();
const messageListeners = new Set<() => void>();

/** The locale the document is in or an empty string before any document says. */
export function currentLocale(): string {
  return current;
}

/** The locales the application supports, in the order its configuration lists them. An application with one locale answers that locale alone. The same list is answered until it changes. */
export function currentLocales(): readonly string[] {
  if (listed) return listed;
  if (alone[0] !== current) alone = current ? [current] : [];
  return alone;
}

/** Calls `listener` whenever the document's locale changes; the returned function stops it. */
export function subscribeLocale(listener: LocaleListener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Calls `listener` whenever what `t` answers may change: the locale changes or a catalog is held. The returned function stops it. */
export function subscribeMessages(listener: () => void): () => void {
  messageListeners.add(listener);
  return () => {
    messageListeners.delete(listener);
  };
}

function messagesChanged(): void {
  for (const listener of Array.from(messageListeners)) listener();
}

/** Makes `tag` the document's locale: `<html lang>` in its BCP 47 spelling, `data-sf-locale` in the application's and every listener told. Same tag, nothing happens. */
export function setLocale(tag: string): void {
  if (tag === current) return;
  current = tag;
  if (typeof document !== "undefined") {
    document.documentElement.setAttribute("lang", tag.replace(/_/g, "-"));
    document.documentElement.setAttribute("data-sf-locale", tag);
  }
  for (const listener of Array.from(listeners)) listener(tag);
  messagesChanged();
}

/** Reads the locale the server wrote on the document. Nothing written leaves the current one. */
export function adoptLocale(): void {
  if (typeof document === "undefined") return;
  const supported = document.documentElement.getAttribute("data-sf-locales");
  listed = supported ? supported.split(" ") : null;
  const tag = document.documentElement.getAttribute("data-sf-locale");
  if (tag) setLocale(tag);
}

/** A locale's message table: dotted keys to compiled messages, already merged over the default locale's on the server. */
export type Catalog = { readonly [key: string]: Message };

const catalogs = new Map<string, Catalog>();

/** The message table held for `tag` or null when the server has sent none. */
export function catalog(tag: string): Catalog | null {
  return catalogs.get(tag) ?? null;
}

/** Holds `table` as the messages of `tag`, replacing what was held. */
export function setCatalog(tag: string, table: Catalog): void {
  catalogs.set(tag, table);
  messagesChanged();
}

/** Adds the messages of `table` to those held for `tag`. A navigation carries the messages its page names that the page before it lacked. */
export function addCatalog(tag: string, table: Catalog): void {
  catalogs.set(tag, { ...catalogs.get(tag), ...table });
  messagesChanged();
}

/** Reads the catalog the server embedded in the document, `<script type="application/json" data-sf-i18n="fr_FR">`. Nothing embedded leaves what is held. */
export function adoptCatalog(): void {
  if (typeof document === "undefined") return;
  const script = document.querySelector("script[data-sf-i18n]");
  const tag = script?.getAttribute("data-sf-i18n");
  if (!script || !tag) return;
  try {
    setCatalog(tag, JSON.parse(script.textContent ?? "{}") as Catalog);
  } catch {
    // A catalog that does not parse is left out; `t` answers the key itself.
  }
}
