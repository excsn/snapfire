// Written from the standard library's table by `FSR_WRITE_FACADES=1 cargo nextest run -p snapfire_fsr_lower --test facades`. Do not edit.
import { deep } from "../std.js";

/** Whether `a` and `b` are the same value all the way down: primitives as `Object.is` compares them, arrays item by item, objects of one class by their keys in any order, a `Map` by the keys `has` finds, a `Set` by its values in any order and a date by its instant. Runs in a server render and in the browser. */
export const equal: typeof deep.equal = deep.equal;
