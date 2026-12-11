/** What `fsr test` installs before a spec file loads. */
export interface Sf {
    ctx(spec: string): number;
    use(id: number): void;
    session(id: number): string;
    locale(id: number): string;
    calls(id: number): string;
    render(module: string, props: string): string | null;
    load(html: string, url: string): void;
    /** Evaluates the application's entry module again, as a browser does on every page it loads; absent when the application has none. */
    entry?(load: number): Promise<unknown>;
    /** Registers the islands again from modules evaluated for this load, so a module's own state starts over with each document as it does in a browser. */
    islands?(load: number): Promise<unknown>;
    /** Upgrades the page's elements that a definition from an earlier evaluation still names. */
    upgrade?(): void;
    idle(): Promise<void>;
    advance(ms: number): Promise<void>;
}
export declare function sf(): Sf;
/** Runs everything that happens now: microtasks, action calls, their re-renders and timers already due. A timer set for later waits for `advance`. */
export declare function settle(): Promise<void>;
/** Moves the clock `ms` forward and settles, so timers due by then fire in order. Time never passes on its own. `Date.now()`, `new Date()` and `performance.now()` read this clock, which each test starts at 0. */
export declare function advance(ms: number): Promise<void>;
export declare class AssertionError extends Error {
    constructor(message: string);
}
/** Values the way a test reads them: `1n` and `1` stay distinct, strings are quoted. */
export declare function show(value: unknown, depth?: number): string;
