/** The document's locale, as the application spells it: read from `<html data-sf-locale>` at boot, replaced by the `L` row of every payload a navigation applies. */
import type { Message } from "./message.js";
type LocaleListener = (tag: string) => void;
/** The locale the document is in or an empty string before any document says. */
export declare function currentLocale(): string;
/** The locales the application supports, in the order its configuration lists them. An application with one locale answers that locale alone. The same list is answered until it changes. */
export declare function currentLocales(): readonly string[];
/** Calls `listener` whenever the document's locale changes; the returned function stops it. */
export declare function subscribeLocale(listener: LocaleListener): () => void;
/** Calls `listener` whenever what `t` answers may change: the locale changes or a catalog is held. The returned function stops it. */
export declare function subscribeMessages(listener: () => void): () => void;
/** Makes `tag` the document's locale: `<html lang>` in its BCP 47 spelling, `data-sf-locale` in the application's and every listener told. Same tag, nothing happens. */
export declare function setLocale(tag: string): void;
/** Reads the locale the server wrote on the document. Nothing written leaves the current one. */
export declare function adoptLocale(): void;
/** A locale's message table: dotted keys to compiled messages, already merged over the default locale's on the server. */
export type Catalog = {
    readonly [key: string]: Message;
};
/** The message table held for `tag` or null when the server has sent none. */
export declare function catalog(tag: string): Catalog | null;
/** Holds `table` as the messages of `tag`, replacing what was held. */
export declare function setCatalog(tag: string, table: Catalog): void;
/** Adds the messages of `table` to those held for `tag`. A navigation carries the messages its page names that the page before it lacked. */
export declare function addCatalog(tag: string, table: Catalog): void;
/** Reads the catalog the server embedded in the document, `<script type="application/json" data-sf-i18n="fr_FR">`. Nothing embedded leaves what is held. */
export declare function adoptCatalog(): void;
export { };
