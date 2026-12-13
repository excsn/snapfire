// Written from the standard library's table by `FSR_WRITE_FACADES=1 cargo nextest run -p snapfire_fsr_lower --test facades`. Do not edit.
import { content } from "../std.js";
export type { CollectionEntry, InstallableApp } from "../std.js";

/** The entries of the collection a mounted site publishes, named `<site>:<collection>`, as that site's build wrote them. It follows the site as it is mounted now. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const collection: typeof content.collection = content.collection;

/** Each site mounted here whose `[pwa]` makes it an app of its own, for a page that offers to install them. It follows the sites as they are mounted now. Runs in every host body: loaders, actions, route handlers, middleware and terminal programs. */
export const installable: typeof content.installable = content.installable;
