export interface TelemetryOptions {
    /** Where the report goes, as a POST of JSON. */
    beacon: string;
    app: string;
    version: string;
    /** The share of page views that report, from 0 to 1. */
    sample?: number;
    /** A page whose largest paint takes at least this long reports the trace id the server named, so the report can lead to the server's side of it. Leave it out to report none. */
    slowMs?: number;
}
/**
 * Reports what a visit measured each time the page is hidden: the page's web vitals once, island mount times,
 * client navigations, errors and the visit's session. Everything is filed under a route pattern the server named and
 * never under a URL. The session id is random per visit and nothing names the person.
 */
/**
 * Interaction to Next Paint as the web vitals define it: the 98th percentile of the page's interactions, one set
 * aside for every 50. `longest` is each interaction's longest event duration, longest first; `interactions` is how
 * many the page saw, those too short to be measured included. `undefined` before any interaction.
 */
export declare function interactionToNextPaint(longest: readonly number[], interactions: number): number | undefined;
export declare function enableTelemetry(options: TelemetryOptions): void;
