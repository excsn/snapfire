export type RefValue = {
    readonly kind: "action" | "module";
    readonly id: string;
};
export type VariantValue = {
    readonly tag: string;
    readonly payload?: SfValue;
};
export type DoubleValue = {
    readonly value: number;
};
export declare function ref(kind: "action" | "module", id: string): RefValue;
export declare const actionRef: (id: string) => RefValue;
export declare const moduleRef: (id: string) => RefValue;
export declare function variant(tag: string, payload?: SfValue): VariantValue;
/** A number the server must read as a double, whatever its magnitude. JS has one number type, so `0` and `2` encode as integers and a contract saying `f64` refuses them; `f64(0)` says which one was meant. Decoding never returns this: a double comes back as a plain number. */
export declare function f64(value: number): DoubleValue;
export declare function isRef(v: unknown): v is RefValue;
export declare function isVariant(v: unknown): v is VariantValue;
/** Whether a union value carries `tag`, narrowing it to that arm: `is(category, "done")`. `tag` must be one of the union's tags. The server render reads it as `value.tag === tag`. */
export declare function is<U extends {
    readonly tag: string;
}, T extends U["tag"]>(value: U, tag: T): value is Extract<U, {
    readonly tag: T;
}>;
export declare function isDouble(v: unknown): v is DoubleValue;
export type SfValue = null | undefined | boolean | number | bigint | string | Uint8Array | Uint8ClampedArray | Int8Array | Int16Array | Uint16Array | Int32Array | Uint32Array | BigInt64Array | BigUint64Array | Float32Array | Float64Array | SfValue[] | Date | URL | ArrayBuffer | DataView | RegExp | Map<SfValue, SfValue> | Set<SfValue> | RefValue | VariantValue | DoubleValue | {
    [key: string]: SfValue;
};
/** Decodes the JSON pair's output back into JS values. Untagged JSON passes through untouched. */
export declare function decodeValue(json: unknown): SfValue;
/** Encodes JS values into the JSON pair's tagged form for the server. JS has one number type, so an integral number arrives as an Int; a `Uint8Array` arrives as bytes and any other typed array under its element. */
export declare function encodeValue(v: SfValue): unknown;
