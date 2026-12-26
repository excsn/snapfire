import { type Component, type Ref } from "vue";
import { type MountTiming, type Mounter, type Patcher, type Props, type Unmounter } from "./boot.js";
import { type StoreKey } from "./store.js";
export declare const vueMounter: Mounter;
export declare const vueUnmounter: Unmounter;
export declare const vuePatcher: Patcher;
/** The neutral store as a Vue ref: `const region = useStore(regionKey, "all")`, readable and writable, following every other island that shares the key. A hydrating island starts from the value the server rendered it from, which its props carry, or from `initial` for a key the server held none of, and moves to the store's once mounted, so a key that moved in the meantime never fails the hydration. Call it in `setup`, so the subscription ends with the component. */
export declare function useStore<T>(key: StoreKey<T>, initial: T): {
    value: T;
};
/** The path of the page in the address bar as a Vue ref, without the locale's prefix or the query. Call it in `setup`. */
export declare function usePath(): Readonly<Ref<string>>;
/** The query of the page in the address bar as a Vue ref, each value by its name. Call it in `setup`. */
export declare function useQuery(): Readonly<Ref<{
    readonly [name: string]: string;
}>>;
/** The params of the route in the address bar as a Vue ref. Call it in `setup`. */
export declare function useParams(): Readonly<Ref<{
    readonly [name: string]: string;
}>>;
/** The document's locale as a Vue ref, following every navigation that changes it. Call it in `setup`, so the subscription ends with the component. */
export declare function useLocale(): Readonly<Ref<string>>;
/** Whether the navigation a click on the enclosing link started is still in flight, as a reactive `{ pending }`: the `Link` this component renders inside, else the link the server placed this island in. It turns false once the page the link names is shown. Call it in `setup`, so the subscription ends with the component. */
export declare function useLinkStatus(): {
    readonly pending: boolean;
};
/** What [`Mount`] takes: the module id the registry knows the island under, the props it is mounted with and re-patched from, plus the timing that schedules it. */
export interface MountProps {
    module: string;
    props?: Props;
    when?: MountTiming;
}
/** The element content placed at `#name` goes in: `<div id="name">` unless `as` names another tag, with the other attributes falling through. The server writes what is placed at it inside it. Vue leaves an element with no children of its own as it finds it, in an island as in the shell. */
export declare const Place: Component;
/**
 * Places an island by module id inside a Vue tree, for a component holding
 * one another framework mounts: the registry entry decides the mounter, so
 * this writes the marker the boot runtime reads and never renders the child
 * itself. Nothing rendered it on the server, so it is mounted fresh and
 * patched from here whenever its props change.
 */
export declare const Mount: Component;
/** Renders its default slot with a late loader field once the field has arrived, as `value`. Until then it renders its `#fallback` slot. The server waits for the field, so a page it renders holds the value and never shows the fallback of a part that did not move. */
export declare const Await: Component;
/** An anchor with the marks the navigator reads, for a Vue island. Attributes pass through as `<a>`'s. */
export declare const Link: Component;
/** The placeholder the server writes for a video hosted elsewhere, for a component the browser renders. */
export declare const Embed: Component;
/** The `<picture>` the server writes for the same attributes, for a Vue island. */
export declare const Picture: Component;
