# API Reference: snapfire_fsr_core

The shared types of SnapFire FSR: the value model, the payload tree, the render plan, module identity, fingerprinting, the extension contract, plain JSON, dates, file locks and the shapes and conversions a record is written against.

## Contents

* [1. Type Aliases and Constants](#1-type-aliases-and-constants)
  * [`Props`](#props)
  * [`Data`](#data)
  * [`Params`](#params)
  * [`Text`](#text)
  * [`Key`](#key)
  * [`Items`](#items)
  * [`ValueHasher`](#valuehasher)
  * [`CARD_MAX_SIDE`](#card_max_side)
* [2. The Value Model](#2-the-value-model)
  * [`Value`](#value)
  * [`ValueStr`](#valuestr)
  * [`ValueSeq`](#valueseq)
  * [`ValueMap`](#valuemap)
  * [`Fields`](#fields)
  * [`Collection`](#collection)
  * [`RefKind`](#refkind)
  * [`TypedElement`](#typedelement)
  * [`TypedArray`](#typedarray)
  * [`value::typed`](#valuetyped)
  * [`Dynamic`](#dynamic)
  * [`reaches` and `collect_cycles`](#reaches-and-collect_cycles)
  * [`on_enough_stack`](#on_enough_stack)
* [3. The Payload Tree](#3-the-payload-tree)
  * [`Html`](#html)
  * [`SlotId`](#slotid)
  * [`Node`](#node)
  * [`Place`](#place)
  * [`is_place_name`](#is_place_name)
* [4. The Render Plan](#4-the-render-plan)
  * [`NodeId`](#nodeid)
  * [`SlotName`](#slotname)
  * [`DataSourceId`](#datasourceid)
  * [`CacheKey`](#cachekey)
  * [`PlanNode`](#plannode)
* [5. Module Identity](#5-module-identity)
  * [`ModuleId`](#moduleid)
  * [`FunctionId`](#functionid)
* [6. Fingerprinting](#6-fingerprinting)
  * [`Fingerprint`](#fingerprint)
  * [`CanonicalKey`](#canonicalkey)
* [7. Extensions](#7-extensions)
  * [`Reach`](#reach)
  * [`Ambient`](#ambient)
  * [`Taints`](#taints)
  * [`FETCH_SERVICE`](#fetch_service)
  * [`FileRoots`](#fileroots)
  * [`FileGrants`](#filegrants)
  * [`Table`](#table)
  * [`Catalogs`](#catalogs)
  * [`Message`](#message)
  * [`Part`](#part)
  * [`Format`, `Number` and `Length`](#format-number-and-length)
  * [`Fault`](#fault)
  * [`Ty`, `Field` and `Signature`](#ty-field-and-signature)
  * [Argument helpers](#argument-helpers)
* [8. Plain JSON](#8-plain-json)
  * [`stringify`](#stringify)
  * [`to_json`](#to_json)
  * [`to_value`](#to_value)
  * [`number_text`](#number_text)
* [9. Durations and Dates](#9-durations-and-dates)
  * [`parse_duration`](#parse_duration)
  * [`iso_string`](#iso_string)
  * [Calendar arithmetic](#calendar-arithmetic)
* [10. Locks](#10-locks)
  * [`exclusive` and `shared`](#exclusive-and-shared)
  * [`once`](#once)
* [11. Records](#11-records)
  * [`Type`](#type)
  * [`Field`](#field)
  * [`Limits`](#limits)
  * [`Bound`, `Finite` and `TextFormat`](#bound-finite-and-textformat)
  * [`Variant`](#variant)
  * [`TypeDef`](#typedef)
  * [`Upload`](#upload)
  * [`Types`](#types)
  * [`ContractType`](#contracttype)
  * [`define_once`](#define_once)
  * [`FromNativeValue` and `IntoNativeValue`](#fromnativevalue-and-intonativevalue)
  * [`options`](#options)
  * [`files`](#files)
* [12. The Request Context](#12-the-request-context)
  * [`Access`](#access)
  * [`ContextField`](#contextfield)
  * [`Ties`](#ties)
  * [`ctx_members`](#ctx_members)
  * [`field_names`, `mock_keys` and `test_imports`](#field_names-mock_keys-and-test_imports)
  * [`listed`](#listed)
  * [`DEFAULT_LOCALE`](#default_locale)
  * [`SCHEMES`](#schemes)
  * [`RequestField`](#requestfield)
  * [`Written`](#written)
  * [`request_line_members` and `mock_request_type`](#request_line_members-and-mock_request_type)
  * [`BodyKind`](#bodykind)
  * [`Extra`](#extra)
  * [`Exports`](#exports)
  * [`HANDLER_METHODS`](#handler_methods)
* [13. The Names of a Body Test](#13-the-names-of-a-body-test)
  * [`Declaration`](#declaration)
  * [`Declares` and `Asks`](#declares-and-asks)
  * [`Modifier`](#modifier)
  * [`MockMethod`](#mockmethod)
  * [`MockAct`](#mockact)
  * [`AssertMethod`](#assertmethod)
  * [`ExpectHelper`](#expecthelper)
  * [`AnyOf`](#anyof)
  * [`TraceField`](#tracefield)
  * [`modified_type`, `mock_function_members`, `assert_object` and `any_of_type`](#modified_type-mock_function_members-assert_object-and-any_of_type)
  * [`any_types`](#any_types)
* [14. Module Specifiers](#14-module-specifiers)
  * [`specifier`](#specifier)
  * [`pattern`](#pattern)
* [15. Error Handling](#15-error-handling)
  * [`FailureKind`](#failurekind)
  * [`Fail`](#fail)
  * [`ServiceError`](#serviceerror)
  * [`ParseModuleIdError`](#parsemoduleiderror)
  * [`ParseFunctionIdError`](#parsefunctioniderror)
  * [`DynamicError`](#dynamicerror)
  * [`Unwritable`](#unwritable)
  * [`OnceError`](#onceerror)

## 1. Type Aliases and Constants

### `Props`

What a `Node::Client` passes to a component.

* `pub type Props = ValueMap`

### `Data`

What a data source returns for one plan node.

* `pub type Data = ValueMap`

### `Params`

Matched route parameters.

* `pub type Params = indexmap::IndexMap<String, String>`
* Values are strings and are not parsed by this crate.

### `Text`

What a `ValueStr` holds.

* `pub type Text = smol_str::SmolStr`: up to 23 bytes inline, longer text shared behind one reference count.

### `Key`

A field name of an object.

* `pub type Key = smol_str::SmolStr`

### `Items`

What a `ValueSeq` holds.

* `pub type Items = Vec<Value>`

### `ValueHasher`

* `pub type ValueHasher = foldhash::fast::RandomState`: the hasher behind `Fields`. It is seeded per instance and must not be replaced with a fixed-state hasher.

### `CARD_MAX_SIDE`

* `pub const CARD_MAX_SIDE: u32 = 8192`: the largest side of a card image, in pixels.

## 2. The Value Model

Every type that may cross the server/browser boundary.

### `Value`

One value in the model. `Debug`, `Clone`, `PartialEq`. Not `Eq` or `Hash`.

* `Null`
* `Undefined`: JavaScript's `undefined`, distinct from `Null`. A field holding it is left out where the value is written as JSON.
* `Bool(bool)`
* `Int(i128)`: every signed integer and every unsigned one that fits.
* `UInt(u128)`: for magnitudes above `i128::MAX`.
* `F32(f32)`
* `F64(f64)`: distinct from `F32`. Nothing widens `F32` to `F64`.
* `Str(ValueStr)`
* `Bytes(Vec<u8>)`: never equal to `Str` of the same bytes. A `Uint8Array` is this.
* `TypedArray(TypedArray)`: a typed array of any other element.
* `Seq(ValueSeq)`
* `Map(ValueMap)`
* `Variant { tag: String, payload: Option<Box<Value>> }`: `payload: None` and `payload: Some(Value::Null)` are different values.
* `Ref { kind: RefKind, id: String }`

Constructors and conversions:

* `pub fn int(v: impl Into<i128>) -> Value`
* `pub fn uint(v: u128) -> Value`: `Int` when the value fits `i128`, `UInt` otherwise.
* `pub fn str(v: impl Into<ValueStr>) -> Value`
* `pub fn seq(items: impl Into<ValueSeq>) -> Value`
* `pub fn action_ref(id: impl Into<String>) -> Value`: `Ref` with `RefKind::Action`. There is no constructor for `RefKind::Module`.
* `pub fn typed_array(element: TypedElement, data: Vec<u8>) -> Option<Value>`: the typed array of `element` whose items are `data`, packed little-endian. `Bytes` for `Uint8`, a `TypedArray` for any other. `None` when `data` is not a whole number of elements.
* `pub fn as_typed_array(&self) -> Option<(TypedElement, &[u8])>`: the element and the packed items of `Bytes` or a `TypedArray`.
* `From<bool>` is `Bool`. `From<&str>` and `From<String>` are `Str`. `From<i64>` and `From<u64>` are `Int`. `From<f64>` is `F64`. There is no `From<f32>`.

Methods:

* `pub fn frozen(&self) -> Value`: this value and all it holds, kept for the life of the process. A clone copies a pointer and a drop does nothing. The memory is never released.
* `pub fn frozen_root(&self) -> Option<Value>`: for a frozen object or array, the frozen value it was made part of.
* `pub fn address(&self) -> Option<usize>`: the address of an object or array, its identity while it lives. `None` for any other value.
* `pub fn nested_past(&self, limit: usize) -> bool`: whether objects and arrays nest deeper than `limit`. Does not recurse.

Equality:

* Floats compare by canonical bits. Every NaN equals every other NaN and `0.0` is not equal to `-0.0`.
* `UInt(n)` equals `Int(n)` when `n` fits `i128`.
* Map equality ignores insertion order.
* Equal values have equal fingerprints.

### `ValueStr`

A string of the value model. `Clone`, `Default`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Hash`, `Debug`, `Display`.

* `pub struct ValueStr(Text)`: read as `str` through `Deref`. `Borrow<str>` and `AsRef<str>`.
* `pub fn as_str(&self) -> &str`
* `pub fn into_text(self) -> Text`
* `pub fn frozen(&self) -> ValueStr`: a long string kept for the life of the process.
* `From<&str>`, `From<String>`, `From<&String>`, `From<Cow<str>>`, `From<Key>` and `From<&Key>`. `String: From<ValueStr>`.
* Compares equal with `str`, `&str` and `String`.

### `ValueSeq`

An array, copy on write. Clones share one array. `Clone`, `Default`, `Debug`, `PartialEq`, `PartialEq<Items>`.

* Read as `Items` through `Deref`. `DerefMut` copies the array first when it is shared, so the write reaches this holder only.
* `pub fn through(&self) -> Option<&mut Items>`: the shared array itself, so a write reaches every holder. `None` for a frozen array. No reference into the array may be alive across the write.
* `pub fn kind(&self) -> Collection`
* `pub fn with_kind(self, kind: Collection) -> Self`
* `pub fn holders(&self) -> usize`: how many holders share the array. `usize::MAX` for a frozen one.
* `pub fn is_frozen(&self) -> bool`
* `pub fn same(&self, other: &Self) -> bool`: whether both hold one array.
* `pub fn addr(&self) -> usize`: the array's address.
* `pub fn into_items(self) -> Items`
* `From<Items>`, `FromIterator<Value>`, `IntoIterator` by value and by reference, `Extend<Value>`.
* Dropping the last holder releases nested arrays and objects without recursing as deep as they nest.

### `ValueMap`

An object, insertion-ordered and copy on write. Clones share one object. `Clone`, `Default`, `Debug`, `PartialEq`, `PartialEq<Fields>`.

* Read as `Fields` through `Deref`. `DerefMut` copies first when the object is shared.
* `pub fn through(&self) -> Option<&mut Fields>`, `kind`, `with_kind`, `holders`, `is_frozen`, `same` and `addr`, as on `ValueSeq`.
* `pub fn into_fields(self) -> Fields`
* `pub fn into_fields_with_room(self, room: usize) -> Fields`: `into_fields` with room for `room` more fields. Taken in place when nothing else holds it, copied once otherwise.
* `From<Fields>`, `FromIterator<(impl Into<Key>, Value)>`, `IntoIterator` by value and by reference, `Extend`.
* There is no `ValueMap::new`. Use `ValueMap::default()`.
* Serialization emits insertion order. Equality and the fingerprint ignore it.

### `Fields`

An object's fields in insertion order. `Clone`, `Default`, `Debug`, `PartialEq`. Past 8 fields, a hash table of positions finds a key.

* `pub fn new() -> Self`
* `pub fn with_capacity(capacity: usize) -> Self`
* `pub fn with_capacity_and_hasher<H>(capacity: usize, _hasher: H) -> Self`: the hasher argument is ignored.
* `pub fn copy_with_room(&self, room: usize) -> Fields`
* `pub fn reserve(&mut self, more: usize)`
* `pub fn len(&self) -> usize`
* `pub fn is_empty(&self) -> bool`
* `pub fn get<Q: AsRef<str> + ?Sized>(&self, key: &Q) -> Option<&Value>`. `get_mut`, `get_key_value` and `contains_key` take the same key bound.
* `pub fn get_index(&self, at: usize) -> Option<(&Key, &Value)>`
* `pub fn insert(&mut self, key: impl Into<Key>, value: Value) -> Option<Value>`: replaces in place or appends.
* `pub fn shift_remove<Q>(&mut self, key: &Q) -> Option<Value>`: keeps the order of the rest. `remove` is `shift_remove`.
* `pub fn swap_remove<Q>(&mut self, key: &Q) -> Option<Value>`: moves the last field into the gap.
* `pub fn retain(&mut self, keep: impl FnMut(&Key, &mut Value) -> bool)`
* `pub fn clear(&mut self)`
* `pub fn sort_keys(&mut self)`
* `iter`, `iter_mut`, `keys`, `values`, `values_mut`, `into_keys` and `into_values`: double-ended and exact-size.
* `pub fn entry(&mut self, key: impl Into<Key>) -> Entry<'_>`, with `or_insert(value)`, `or_insert_with(make)` and `or_default()`.
* `Index<&str>`, `FromIterator<(impl Into<Key>, Value)>`, `Extend` and `IntoIterator`.

### `Collection`

Which JavaScript collection an object or array stands for. `Clone`, `Copy`, `Debug`, `Default`, `PartialEq`, `Eq`.

* `Plain`, the default.
* `Map`: a JavaScript `Map`, kept as an object of its keys.
* `Set`: a JavaScript `Set`, kept as an array of its items.
* `Opaque`: an object of the platform's whose fields JavaScript does not enumerate, such as an `Intl.Locale`. JSON writes it as `{}`.
* `Buffer`: an `ArrayBuffer` or a `SharedArrayBuffer`, kept as an array of its bytes. JSON writes it as `{}`.
* `View`: a `DataView` over a buffer of its own, kept as a `Buffer` is. JSON writes it as `{}`.
* `Typed(TypedElement)`: a typed array while a lowered body works on it, kept as an array of its items already converted to the element. It leaves the body as `Value::Bytes` or a `Value::TypedArray`.
* Equality, the fingerprint and the wire ignore it.

### `RefKind`

What a `Ref` names. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

* `Action`: a server action.
* `Module`: a client module.
* The same id under two kinds is two different values.

### `TypedElement`

The element a typed array holds, named as its constructor names it without `Array`. `Clone`, `Copy`, `Debug`, `PartialEq`, `Eq`, `Hash`. It serialises as its short name.

* `Int8`, `Uint8`, `Uint8Clamped`, `Int16`, `Uint16`, `Int32`, `Uint32`, `Float16`, `Float32`, `Float64`, `BigInt64`, `BigUint64`
* `pub const ALL: [TypedElement; 12]`: every element in the order above.
* `pub fn name(self) -> &'static str`: `"Int16"`.
* `pub fn of(name: &str) -> Option<TypedElement>`
* `pub fn constructor(self) -> &'static str`: `"Int16Array"`.
* `pub fn of_constructor(constructor: &str) -> Option<TypedElement>`
* `pub fn tag(self) -> &'static str`: the short name the wire and a contract write. In the order above: `i8`, `u8`, `u8c`, `i16`, `u16`, `i32`, `u32`, `f16`, `f32`, `f64`, `i64`, `u64`.
* `pub fn of_tag(tag: &str) -> Option<TypedElement>`
* `pub fn bytes(self) -> usize`: the bytes one element takes.
* `pub fn is_big(self) -> bool`: whether JavaScript reads an element as a bigint. `BigInt64` and `BigUint64` do.
* `pub fn stored(self, n: f64) -> f64`: the number an element holds once `n` is written to it. An integer wraps to its width, `Uint8Clamped` clamps and rounds half to even and a float rounds to its precision. An integer element holds one zero and a float element keeps a negative zero.
* `pub fn stored_big(self, n: i128) -> i128`: the bigint a 64-bit element holds once `n` is written to it, wrapped to 64 bits.
* `pub fn pack<'a>(self, items: impl IntoIterator<Item = &'a Value>) -> Option<Vec<u8>>`: the items packed little-endian, each as `stored` or `stored_big` stores it. `None` when an item is not a number. A 64-bit element takes only an `Int` or a `UInt`. Every NaN is written as the one quiet NaN.
* `pub fn unpack(self, data: &[u8]) -> Vec<Value>`: the items as JavaScript reads them, an `F64` each and an `Int` for a 64-bit element. Bytes past the last whole element are left out.
* `pub fn read(self, raw: &[u8]) -> Value`: the item the first `bytes()` bytes pack. Panics when `raw` is shorter.

### `TypedArray`

A typed array: its element and its items packed little-endian. `Debug`, `Clone`, `PartialEq`, `Eq`. A `Uint8Array` is `Value::Bytes`, so no `TypedArray` holds `Uint8`.

* `pub fn from_le_bytes(element: TypedElement, data: Vec<u8>) -> Option<TypedArray>`: `None` for `Uint8` and when `data` is not a whole number of elements.
* `pub fn from_i8s(items: &[i8]) -> TypedArray`, `from_clamped(&[u8])`, `from_i16s(&[i16])`, `from_u16s(&[u16])`, `from_i32s(&[i32])`, `from_u32s(&[u32])`, `from_f16_bits(&[u16])`, `from_f32s(&[f32])`, `from_f64s(&[f64])`, `from_i64s(&[i64])`, `from_u64s(&[u64])`: an array of that element. `from_f16_bits` takes each half-precision item as its 16 bits.
* `pub fn to_i8s(&self) -> Option<Vec<i8>>`, `to_clamped`, `to_i16s`, `to_u16s`, `to_i32s`, `to_u32s`, `to_f16_bits`, `to_f32s`, `to_f64s`, `to_i64s`, `to_u64s`: the items of an array of that element, `None` for any other element.
* `pub fn element(&self) -> TypedElement`
* `pub fn len(&self) -> usize`: how many items it holds.
* `pub fn is_empty(&self) -> bool`
* `pub fn as_le_bytes(&self) -> &[u8]`
* `pub fn into_le_bytes(self) -> Vec<u8>`
* `pub fn items(&self) -> Vec<Value>`: `TypedElement::unpack` over the items.
* `impl From<TypedArray> for Value`
* The element is part of the value. Arrays of `Float32` and `Float64` holding `1.0` differ. Neither equals a `Seq` of the same numbers.
* Every NaN of a float element is held as the one quiet NaN, so two arrays of the same items are equal and hash the same.
* `pub fn typed_array::f16round(x: f64) -> f64`: `Math.f16round`, the nearest half-precision value with ties to even and an infinity past 65504.

### `value::typed`

The tags of a `Value::Variant` that stands for a JavaScript value with no arm of its own.

* `pub const DATE: &str = "$date"`: payload is milliseconds since the epoch.
* `pub const MAP: &str = "$map"`: payload is an array of `[key, value]` pairs.
* `pub const SET: &str = "$set"`: payload is an array.
* `pub const BIGINT: &str = "$bigint"`: payload is an integer.
* `pub const URL: &str = "$url"`: payload is the href.
* `pub const TEMPORAL: &str = "$temporal"`: payload is `[type, text]`, a `Temporal` type's name and its canonical string.
* `pub const ARRAY_BUFFER: &str = "$arraybuffer"`: payload is the buffer's bytes, `Value::Bytes`.
* `pub const DATA_VIEW: &str = "$dataview"`: payload is the view's bytes, `Value::Bytes`.
* `pub const REGEXP: &str = "$regexp"`: payload is `[source, flags]`.
* `pub const ALL: [&str; 9]`: the tags above from `DATE` to `REGEXP`, the ones the browser makes a real type from.
* `pub const SYMBOL: &str = "$symbol"`: a symbol from `Symbol.for`, payload its key. JSON leaves it out of an object and writes `null` in an array.
* `pub const RAW_JSON: &str = "$rawJSON"`: `JSON.rawJSON(text)`, payload the text JSON writes as it is.
* `pub const PROTOTYPE: &str = "$prototype"`: a built-in constructor's `prototype`, payload the constructor's name.
* `pub const DEFERRED: &str = "$deferred"`: the field marking the object that stands for a promise `Promise.withResolvers()` made.
* `pub const WRAPPER: &str = "$wrapper"`: `new Number`, `new Boolean` or `new String`, payload the primitive it wraps, which JSON writes.
* `pub const REGEX: &str = "$regex"`: the field holding a regular expression's pattern in the object that stands for it. JSON writes that object as `{}`.
* `pub const REGEX_FLAGS: &str = "$flags"`: the field holding its flags.
* `pub const ALL: [&str; 6]`
* `pub fn temporal(value: &Value) -> Option<(&str, &str)>`: a Temporal value's type name and string.
* `pub fn temporal_value(kind: &str, text: &str) -> Value`: the Temporal value of type `kind` whose string is `text`.

### `Dynamic`

Data whose shape a contract does not declare. `Debug`, `Clone`, `PartialEq`.

* `pub struct Dynamic(pub Value)`. `From<Value>` and `Value: From<Dynamic>`.
* `pub fn from_serde<T: Serialize + ?Sized>(value: &T) -> Result<Dynamic, DynamicError>`: writes no JSON. A unit enum variant becomes its name and a variant with data becomes a one-field map.
* `pub fn to_serde<T: DeserializeOwned>(&self) -> Result<T, DynamicError>`: a whole float reads as an integer. `Undefined` reads as absent.
* `pub fn from_json(json: &serde_json::Value) -> Dynamic`: `json::to_value`.
* `pub fn to_json(&self) -> Result<serde_json::Value, DynamicError>`: `json::to_json`.

### `reaches` and `collect_cycles`

* `pub fn reaches(value: &Value, target: usize, budget: usize) -> Option<bool>`: whether `value` reaches the object or array at address `target`. It looks at no more than `budget` objects and arrays or 16 levels down. It returns `None` when it gives up. A frozen value is not searched.
* `pub fn collect_cycles(candidates: Vec<Value>)`: frees the objects and arrays reachable from `candidates` that only hold each other. One held from outside survives with all it reaches. Call it only where nothing borrows a value reached from `candidates`.

### `on_enough_stack`

* `pub fn on_enough_stack<T>(f: impl FnOnce() -> T) -> T`: runs `f`, growing the thread's stack first when less than the margin is left.

## 3. The Payload Tree

What a response renders to.

### `Html`

Trusted markup. `Debug`, `Clone`, `PartialEq`, `Eq`.

* `pub struct Html(pub String)`
* Serialized without escaping. Anything untrusted placed in it reaches the browser unescaped.

### `SlotId`

A streaming slot within one response. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Hash`, `PartialOrd`, `Ord`.

* `pub struct SlotId(pub u32)`
* The assembler allocates them, unique per response. An id made elsewhere can collide with an allocated one.

### `Node`

One node of the payload tree. Eight variants. `Debug`, `Clone`, `PartialEq`. Not `Eq` or `Hash`.

* `Text(Cow<'static, str>)`: escaped by the HTML encoding.
* `Raw(Html)`: written verbatim.
* `Seq(Vec<Node>)`
* `Client { module: ModuleId, props: Props, children: Vec<Node>, rendered: bool }`: an island.
  * `children` is what the server rendered when `rendered` is true, else the regions it offers the browser, such as the content passed into the component.
  * `rendered` is false under the null evaluator.
* `Pending { slot: SlotId, fallback: Box<Node> }`: a hole a later stream row fills. The fallback is carried inline.
* `Slot(SlotName)`: where a child segment goes inside an island's own markup. The assembler replaces it with the child's node. A serializer writes nothing for one.
* `Placed { target: Place, nodes: Vec<Node> }`: content written at `target` instead of where the node sits. A navigation that replaces the segment the node sits in removes it.
* `Outlet(String)`: where content placed at `Place::Named` of this name is written, inside the element whose id is the name.
* `pub fn text(v: impl Into<Cow<'static, str>>) -> Node`
* `pub fn raw(v: impl Into<String>) -> Node`: wraps the string in `Html`.

### `Place`

Where a `Node::Placed` writes its content. `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`. `#[non_exhaustive]`.

* `Body`: the end of the document's body.
* `Named(String)`: inside the element a `Node::Outlet` of this name sits in.
* `pub fn spelling(&self) -> Cow<'_, str>`: `body` for the body, `#` followed by the name for a named place.
* `pub fn parse(target: &str) -> Option<Place>`: `None` for anything but `body` or `#` and a name `is_place_name` accepts.

### `is_place_name`

* `pub fn is_place_name(name: &str) -> bool`: one or more ASCII letters, digits, `-` and `_`.

## 4. The Render Plan

What a request renders, decided before any data is loaded.

### `NodeId`

One plan node. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Hash`, `PartialOrd`, `Ord`.

* `pub struct NodeId(pub u32)`
* Must be unique within one plan. Loaded data and failures are addressed by it.

### `SlotName`

The slot a child renders into within its parent module. `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`.

* `pub struct SlotName(pub String)`

### `DataSourceId`

The data source a plan node waits on. `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`.

* `pub struct DataSourceId(pub String)`
* This crate does not check that the name exists.

### `CacheKey`

The cache tag of a subtree, which invalidation matches on. `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`.

* `pub struct CacheKey(pub String)`
* It is not the stored key. The runtime composes that from this tag and the request.

### `PlanNode`

One segment of the render plan. `Debug`, `Clone`, `PartialEq`. `#[non_exhaustive]`: build one with `new` and assign the fields.

* `pub id: NodeId`
* `pub module: ModuleId`
* `pub data_source: Option<DataSourceId>`
* `pub deferred: bool`: this segment streams.
* `pub fallback: Option<ModuleId>`: the loading module, rendered from params alone.
* `pub error: Option<ModuleId>`: rendered with params and the failure message when the data source fails. `None` is the built-in error node.
* `pub error_kinds: Vec<(String, ModuleId)>`: error modules by failure kind, keyed by `FailureKind::as_str`. A named kind renders its module instead of `error`.
* `pub cache_key: Option<CacheKey>`
* `pub children: Vec<(SlotName, PlanNode)>`
* `pub keep: Vec<SlotName>`: slots this node leaves unfilled that the browser keeps as they are.
* `pub fn new(id: NodeId, module: ModuleId) -> PlanNode`: every other field `None`, `false` or empty.

## 5. Module Identity

### `ModuleId`

A component's source path and the export it is reached through. `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`, `PartialOrd`, `Ord`. `#[non_exhaustive]`: build one with `new` or by parsing.

* `pub path: String`
* `pub export: String`
* `pub fn new(path: impl Into<String>, export: impl Into<String>) -> ModuleId`
* `Display`: `path#export`.
* `FromStr` with `Err = ParseModuleIdError`: splits on the last `#`. An empty path or export is an error.
* The module's content hash is not part of the id.

### `FunctionId`

A lowered function: the file that defines it, its path in that file and the fingerprint of its lowered body. `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`, `PartialOrd`, `Ord`. `#[non_exhaustive]`: build one with `new` or by parsing.

* `pub module: String`: the file, `src/lib/format.ts`.
* `pub path: String`: the export's name, the binding's name for a function the module does not export, `default` for an `export default` function and a dotted path for a function held in an object, `format.price`.
* `pub fingerprint: u64`: changes when the function's lowered body changes and nothing else in the file.
* `pub fn new(module: impl Into<String>, path: impl Into<String>, fingerprint: u64) -> FunctionId`
* `Display`: `module#path@fingerprint`, the fingerprint as sixteen lowercase hex digits.
* `FromStr` with `Err = ParseFunctionIdError`: splits on the last `@`, then on the last `#`.

## 6. Fingerprinting

### `Fingerprint`

Canonical content hashing: xxh3-64 over a canonical byte string.

* `fn write_canonical(&self, h: &mut xxhash_rust::xxh3::Xxh3)`: required.
* `fn fingerprint(&self) -> u64`: provided. Hashes `write_canonical` into a fresh `Xxh3`.
* Implemented for `Value`, `ValueMap`, `TypedArray`, `Node` and `PlanNode`. Not for `ModuleId`, `Html`, `SlotId`, `NodeId` or `Params`.

Canonical rules:

* Maps hash in sorted key order. Insertion order never affects a digest.
* Every NaN collapses: `f64` NaNs hash as `0x7ff8000000000000` and `f32` NaNs as `0x7fc00000`, as scalars and as typed-array elements.
* A `UInt` that fits `i128` hashes as its `Int` form.
* Every string, byte string, sequence, map and typed array is prefixed with its length as an 8-byte little-endian `u64`.
* Every variant has its own type tag. `Str` and `Bytes` of the same bytes differ, a `TypedArray` and a `Seq` of the same numbers differ, `Int` and `F64` of the same magnitude differ and the two `RefKind`s under one id differ.
* Optional fields write a presence byte. An absent `Variant` payload differs from a `Null` one.
* `F64` and `F32` hash their bits, so `0.0` and `-0.0` differ.
* `m.fingerprint()` and `Value::Map(m).fingerprint()` are equal: both write the `Map` type tag before the entries.
* `PlanNode` writes no leading type tag. `Value` and `Node` always do.
* `NodeId` is inside a plan's digest and `SlotId` is inside a `Pending` node's digest.
* Integers are little-endian. The digest is not portable to a big-endian target.

### `CanonicalKey`

The canonical encoding of a value as bytes, for a key compared byte for byte rather than by hash. Its bytes are the ones `Fingerprint` hashes for a `Value`, so the canonical rules above hold for it. `Clone`, `Debug`, `Default`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Hash`.

* `pub fn new() -> CanonicalKey`: an empty key.
* `pub fn of(value: &Value) -> CanonicalKey`
* `pub fn push_value(&mut self, value: &Value) -> &mut Self`
* `pub fn push_map(&mut self, map: &ValueMap) -> &mut Self`: the bytes of `Value::Map` over `map`, type tag included.
* `pub fn push_str(&mut self, s: &str) -> &mut Self`: the length as an 8-byte little-endian `u64`, then the bytes.
* `pub fn push_u64(&mut self, n: u64) -> &mut Self`: 8 bytes, little-endian.
* `pub fn as_bytes(&self) -> &[u8]`
* `pub fn fingerprint(&self) -> u64`: xxh3-64 of the bytes. `CanonicalKey::of(v).fingerprint() == v.fingerprint()` for every `Value`.
* A key of several parts is the parts' encodings one after another. Parts pushed in a fixed order give an unambiguous key.

```rust
use snapfire_fsr_core::{CanonicalKey, Fingerprint, Value};

let args = Value::seq(vec![Value::int(1), Value::str("wool")]);
let mut key = CanonicalKey::new();
key.push_str("catalog").push_str("list").push_value(&args);
assert_eq!(CanonicalKey::of(&args).fingerprint(), args.fingerprint());
```

## 7. Extensions

Module `snapfire_fsr_core::ext`: the contract the Rust half of a native extension is written against. `snapfire_fsr_host` and `snapfire_fsr` re-export it as `ext`, with its types at their roots.

### `Reach`

Where a call may run. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

* `Render`: on the server and in the browser. It must give the same answer in both.
* `Body`: on the server only, in a loader, an action, a handler or middleware. Refused on a component's render path.
* `Terminal`: in a terminal program, with no browser half. A render may read the clock.
* `Later`: in a program that keeps running after a handler returns, so a timer, an `await` or a listener can run later.
* `Process`: in a program that starts processes, reads its environment and owns the screen.
* A terminal page may use all five. A web page may use `Render` and `Body` only. The build refuses the others there.
* `pub fn as_str(&self) -> &'static str`: `render`, `body`, `terminal`, `later` or `process`.
* `pub fn needs(&self) -> Option<&'static str>`: why a web page cannot use the reach, worded to follow "`x`, which ...". `None` for `Render` and `Body`.

### `Ambient`

What a call runs under. `Debug`, `Clone`, `PartialEq`, `Eq`, `Default`. `#[non_exhaustive]`: build one with `Default` and the setters.

* `pub locale: String`: the request's locale as the application spells it, such as `fr-FR`. Empty when nothing set one.
* `pub now: i128`: milliseconds since the Unix epoch.
* `pub catalogs: Option<Arc<Catalogs>>`: the catalogs `i18n.t` reads.
* `pub files: Option<Arc<FileRoots>>`: what `file` may reach in a web host. `None` in a terminal program, where a path is relative to the working directory.
* `pub taints: Taints`: the request's values marked as server only, which `taint` adds to.
* `pub types: Option<TypeChecks>`: what holds a value against a contract type, from the host that has the contract. `None` leaves an answer unchecked.
* `pub fn locale(self, locale: String) -> Self`
* `pub fn now(self, now: i128) -> Self`
* `pub fn catalogs(self, catalogs: Option<Arc<Catalogs>>) -> Self`
* `pub fn files(self, files: Option<Arc<FileRoots>>) -> Self`
* `pub fn taints(self, taints: Taints) -> Self`
* `pub fn types(self, types: Option<TypeChecks>) -> Self`
* `pub struct TypeChecks`: `TypeChecks::new(check: impl Fn(&str, Value) -> Result<Value, String> + Send + Sync + 'static)` and `check(&self, name: &str, value: Value) -> Result<Value, String>`: the value conformed to the contract type `name` or why it is not one. `Item[]` names a list of `Item`. `Clone`, `Debug`, `PartialEq` by identity and `Eq`.
* `pub fn bcp47(&self) -> String`: the locale as BCP 47, `fr-FR` for `fr_FR`. `en` when the locale is empty.

### `Taints`

The values one request marked as server only, each with its reason. `Debug`, `Clone`, `Default`. A clone shares the list. Two are equal when they share it.

* `pub const SHORTEST: usize = 8`: the fewest characters a marked string holds.
* `pub fn mark(&self, text: &str, why: &str) -> Result<(), Fail>`: marks `text` for `why`. `Internal` when `text` is shorter than `SHORTEST`. Marking a string again keeps its first reason.
* `pub fn extend(&self, marks: impl IntoIterator<Item = (String, String)>)`: marks strings another list already took, keeping a string's first reason.
* `pub fn marked(&self) -> Vec<(String, String)>`: each marked string with its reason, in the order marked.
* `pub fn held_in(&self, data: &ValueMap) -> Vec<(String, String)>`: the marks whose string `data` holds, whole or inside a longer string, in a value or a key at any depth.
* `pub fn len(&self) -> usize`, `pub fn is_empty(&self) -> bool`

### `FETCH_SERVICE`

* `pub const FETCH_SERVICE: &str = "fetch"`: the service a body's `fetch(url, init)` calls through the service layer.
* `pub const FETCH_METHOD: &str = "request"`: its one method, which takes `url` and `init`.

### `FileRoots`

The directories a web host's bodies may read and write. `Debug`, `Clone`, `PartialEq`, `Eq`.

* `pub fn new(base: impl Into<PathBuf>, roots: Vec<PathBuf>) -> FileRoots`: `base` is the application's directory. Each root is relative to it or absolute. No grants.
* `pub fn with_grants(self, grants: FileGrants) -> Self`: also reaching what `grants` holds, a list shared with whoever grants.
* `pub fn roots(&self) -> &[PathBuf]`
* `pub fn grants(&self) -> &FileGrants`
* `pub fn place(&self, what: &str, path: &str) -> Result<PathBuf, Fail>`: `path` resolved against `base`, with `.` and `..` resolved.
  * It must lie under a root or a grant once links are followed through its longest existing ancestor.
  * Otherwise it is a `Forbidden` failure naming `[files] roots` and the roots by name. With no roots, the failure says the host reads and writes no files.

### `FileGrants`

The paths a person chose outside the roots, in a dialog or by opening them with the application. A granted file is reached alone and a granted folder with everything under it. `Debug`, `Clone`, `Default`. `grant` and `revoke` tell each listener. A clone shares the list. Two are equal when they share it.

* `pub fn grant(&self, path: &Path)`: `path` is absolute. Links are followed as far as it exists.
* `pub fn revoke(&self, path: &Path)`: takes back the grant of `path`. A grant of something under it stays.
* `pub fn granted(&self) -> Vec<PathBuf>`: each granted path with links followed, in the order granted.
* `pub fn on_change(&self, listener: impl Fn(&Path, bool) + Send + Sync + 'static)`: calls `listener` with each path granted (`true`) or taken back (`false`) from then on. A grant of a path already granted and a revoke of one that was not are not heard.

### `Table`

* `pub type Table = BTreeMap<String, Message>`: one locale's messages by dotted key.

### `Catalogs`

Message catalogs, one table per locale, each merged over the default locale's. `Debug`, `Clone`, `PartialEq`, `Eq`, `Default`.

* `pub fn from_tables(default: impl Into<String>, tables: BTreeMap<String, Table>) -> Catalogs`: `tables` by locale tag. `default` names the table that fills in for the others. Each merged table's JSON is written once, here.
* `pub fn is_empty(&self) -> bool`
* `pub fn default_tag(&self) -> &str`
* `pub fn rows(&self) -> Vec<(String, usize)>`: every locale and how many keys its own table held, sorted by tag.
* `pub fn table(&self, tag: &str) -> Option<&Arc<Table>>`: the merged table for `tag`. The default's when `tag` has none.
* `pub fn carrying(self, keys: &BTreeSet<String>) -> Catalogs`: these catalogs with what a document carries cut to `keys`. `lookup` and `table` still answer every message.
* `pub fn json(&self, tag: &str) -> Option<Arc<str>>`: what a document in `tag` carries as JSON, each message in the form `Message::to_wire` writes: `table`, cut to the keys `carrying` was given. `None` when that is nothing.
* `pub fn lookup(&self, tag: &str, key: &str) -> Option<&Message>`
* `pub fn text(&self, tag: &str, key: &str) -> Option<String>`: the message as text with each plain argument left as `{name}`. `None` for a message that formats a value, chooses a case or holds a tag.

### `Message`

`message::Message(pub Vec<Part>)`: one translated message as its parts in order. `Debug`, `Clone`, `PartialEq`, `Eq`, `Default`.

* `pub fn parse(source: &str) -> Result<Message, Fault>`: `source` read as ICU MessageFormat 1. An apostrophe quotes text only directly before `{`, `}`, `<`, `>` or, inside a plural, `#`. Two apostrophes are one. A plural and a select must hold an `other` case.
* `pub fn args(&self) -> Vec<(String, Reads)>`: each argument with what it is read as, in the order first met. `Reads` is `Text`, `Number` or `Date` and an argument met twice takes the wider.
* `pub fn tags(&self) -> Vec<String>`: the name of each tag, in the order first met.
* `pub fn is_text(&self) -> bool`: whether it is text alone.
* `pub fn plain(&self) -> Option<String>`: the message as text when it holds text and plain arguments alone, each argument left as `{name}`.
* `pub fn to_wire(&self) -> serde_json::Value`: the form the host and the browser hold. A string for text alone, else a list whose items are text or a list starting with one letter: `["a", name]`, `["n", name, options]`, `["d", name, style]`, `["c", name, style]` for a time, `["p", name, offset, cases]`, `["o", ...]` for an ordinal, `["s", name, cases]`, `["#"]` and `["t", name, message]`.
* `pub fn from_wire(value: &serde_json::Value) -> Option<Message>`: the message `to_wire` wrote.

### `Part`

`message::Part`. `Debug`, `Clone`, `PartialEq`.

* `Text(String)`
* `Arg(String)`: `{name}`.
* `Formatted { arg: String, format: Format }`: `{name, number}`, `{name, date}` or `{name, time}`.
* `Plural { arg: String, ordinal: bool, offset: f64, cases: Vec<(PluralKey, Message)> }`: `PluralKey` is `Exact(f64)` for `=2` or `Category(Category)`. `Category` is `Zero`, `One`, `Two`, `Few`, `Many` or `Other`, with `name()` and `from_name()`.
* `Select { arg: String, cases: Vec<(String, Message)> }`
* `Pound`: `#` inside a plural.
* `Tag { name: String, children: Message }`: `<name>...</name>`.

### `Format`, `Number` and `Length`

* `pub enum message::Format { Number(Number), Date(Length), Time(Length) }`: a date and a time are written in UTC. A time is `Short` or `Medium`.
* `pub struct message::Number { pub unit: Unit, pub min_fraction: Option<u8>, pub max_fraction: Option<u8>, pub grouped: bool, pub sign: Sign }`: `Default` is what `{name, number}` writes. `Unit` is `Plain`, `Percent` or `Currency(String)`. `Sign` is `Auto`, `Always` or `ExceptZero`.
* `pub fn Number::options(&self) -> Vec<(&'static str, Setting)>`: the `Intl.NumberFormat` options the style sets beside the unit's own. `Setting` is `Text(&'static str)`, `Count(u8)` or `Flag(bool)`.
* `pub enum message::Length { Short, Medium, Long, Full }`, with `name()` and `from_name()`.

### `Fault`

`message::Fault { pub at: usize, pub message: String }`: why a message did not parse and how many characters stand before the fault. `Debug`, `Clone`, `PartialEq`, `Eq`, `Display`, `Error`.

### `Ty`, `Field` and `Signature`

The TypeScript declaration of a function FSR provides with no TypeScript of its own. All three are `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

* `pub enum Ty { String, Number, Boolean, Unknown, Void, Undefined, Named(&'static str), Object(&'static [Field]), Union(&'static [Ty]), Function(&'static [Field], &'static Ty), Promise(&'static Ty), Null, BigInt, Array(&'static Ty), Record(&'static Ty) }`: `Array` is `T[]` and `Record` is `Record<string, T>`.
* `pub fn Ty::typescript(&self) -> String`: the type as TypeScript writes it.
* `pub struct Field { pub name: &'static str, pub ty: Ty, pub optional: bool }`
* `pub const fn Field::required(name: &'static str, ty: Ty) -> Field`
* `pub const fn Field::optional(name: &'static str, ty: Ty) -> Field`
* `pub fn Field::typescript(&self) -> String`: `name: T` or `name?: T`.
* `pub struct Signature { pub doc: &'static str, pub generics: &'static [&'static str], pub params: &'static [Field], pub returns: Ty }`
* `pub fn Signature::declare(&self, name: &str) -> String`: `/** doc */` and `export declare function name<T>(a: T): R;`.

### Argument helpers

Read an extension's arguments. `i` counts from 0.

* `pub fn number(what: &str, args: &[Value], i: usize) -> Result<f64, Fail>`: `Int`, `UInt`, `F32` or `F64`, as `f64`.
* `pub fn text<'a>(what: &str, args: &'a [Value], i: usize) -> Result<&'a str, Fail>`
* `pub fn text_opt<'a>(what: &str, args: &'a [Value], i: usize) -> Result<Option<&'a str>, Fail>`: absent, `Null` or `Undefined` is `None`.
* `pub fn option<'a>(what: &str, args: &'a [Value], i: usize, field: &str) -> Result<Option<&'a Value>, Fail>`: a field of an optional options object. `None` when the object or the field is absent, `Null` or `Undefined`.
* `pub fn type_error(what: &str, wanted: &str, got: &Value) -> Fail`: `Internal` with ``{what} wants {wanted}, got {kind}``.
* `pub fn kind_name(value: &Value) -> &'static str`: `null`, `undefined`, `bool`, `int`, `uint`, `float`, `string`, `bytes`, `typed array`, `array`, `object`, `variant` or `ref`.
* A wrong kind fails through `type_error`.
* A missing required argument fails as `Internal` with ``{what} takes a number as argument {n}`` or ``{what} takes a string as argument {n}``, `n` counting from 1.

## 8. Plain JSON

Module `snapfire_fsr_core::json`: the JSON that code outside FSR reads and writes. Nothing is tagged, so a key named `$` is an ordinary key. The encoding between the host and its own client is `snapfire_fsr_payload`.

### `stringify`

* `pub fn stringify(value: &Value, indent: &str, integers: Integers) -> Result<String, Unwritable>`: what `JSON.stringify(value, null, indent)` writes.
  * `Undefined` and `Ref` are left out of an object and written `null` in an array or at the top.
  * A non-finite float is `null`.
  * A `$date` variant is its ISO string. An invalid one is `null`. `$map` and `$set` are `{}`. `$url` is its href. `$temporal` is its string, as `toJSON` writes it.
  * Bytes and typed arrays are objects keyed by index.
  * Any other variant is `{ "tag": .., "payload": .. }`.
* `pub enum Integers { Refuse, Digits }`: `Refuse` refuses an integer as `JSON.stringify` refuses a `BigInt`. `Digits` writes its digits. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

### `to_json`

* `pub fn to_json(value: &Value) -> Result<serde_json::Value, Unwritable>`: `stringify` with no indent and `Integers::Digits`, parsed back.

### `to_value`

* `pub fn to_value(json: &serde_json::Value) -> Value`: an integral number is `Int`, any other number `F64` and an object a map in document order, whatever its keys.

### `number_text`

* `pub fn number_text(n: f64) -> String`: `Number.prototype.toString()`, the shortest digits that read back as the double. Fixed between 1e-7 and 1e21, exponential outside.
* `pub fn write_number(out: &mut String, n: f64)`: `number_text` appended to `out`.

## 9. Durations and Dates

### `parse_duration`

* `pub fn parse_duration(raw: &str) -> Option<Duration>`: `<n>`, `<n>s`, `<n>m`, `<n>h`, `<n>d` or `<n>ms`, `n` a non-negative integer. Surrounding whitespace is ignored. `None` for another unit or an overflow.

### `iso_string`

Module `snapfire_fsr_core::time`: proleptic Gregorian arithmetic over milliseconds since 1970-01-01 UTC.

* `pub const MS_PER_DAY: f64 = 86_400_000.0`
* `pub const MAX_DATE_MS: f64 = 8.64e15`: the largest instant a `Date` holds on either side of 1970.
* `pub fn iso_string(ms: f64) -> Option<String>`: `Date.prototype.toISOString`. A year outside 0 to 9999 is written as a sign and six digits. `None` for an instant no `Date` holds.

### Calendar arithmetic

* `pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64`: days since 1970-01-01.
* `pub fn civil_from_days(z: i64) -> (i64, u32, u32)`: the year, month and day.
* `pub fn civil_from_ms(ms: f64) -> (i64, u32, u32)`: the UTC date of an instant.
* `pub fn clock_from_ms(ms: f64) -> (u32, u32, u32, u32)`: the UTC hours, minutes, seconds and milliseconds of an instant.

## 10. Locks

Module `snapfire_fsr_core::lock`: a lock on a file, the same across threads and processes. It is released when dropped or when the process ends.

### `exclusive` and `shared`

* `pub fn exclusive(path: impl AsRef<Path>) -> io::Result<Held>`: waits until no one else holds `path`, then holds it alone. The file is created when absent and left in place.
* `pub fn shared(path: impl AsRef<Path>) -> io::Result<Held>`: waits until no one holds it alone, then holds it beside other shared holders.
* `pub struct Held`: the lock. `Debug`. `pub fn path(&self) -> &Path`.

### `once`

* `pub fn once<E>(dir: impl AsRef<Path>, key: &str, setup: impl FnOnce() -> Result<(), E>) -> Result<bool, OnceError<E>>`: runs `setup` once for `key` across every thread and process sharing `dir`. `true` when this call ran it.
  * Uses `<dir>/<key>.lock` and records `<dir>/<key>.done` on success.
  * Other callers wait while it runs. A different `key` runs it again.

## 11. Records

Module `snapfire_fsr_core::record`: what `#[derive(Record)]` from `snapfire_fsr_macros` expands against. A crate of records depends on this crate and the macros alone. `snapfire_fsr_service` re-exports the shapes, `ContractType` and `define_once` at its root. `snapfire_fsr_runtime` re-exports the two conversion traits.

The shapes are `Debug`, `Clone`, `PartialEq`, `Eq`, `Serialize` and `Deserialize`. Enums serialise externally tagged in `snake_case`: `Type::Str` is `"str"` and `Type::Optional(Type::Str)` is `{"optional":"str"}`.

### `Type`

The type a value crosses a service boundary as.

* `Null`, `Bool`, `I32`, `I64`, `I128`, `U32`, `U64`, `U128`, `F32`, `F64`, `Str`, `Bytes`
* `Array(TypedElement)`: a typed array of that element. A `Uint8Array` is `Bytes`.
* `Optional(Box<Type>)`
* `List(Box<Type>)`
* `Map(Box<Type>)`: keys are always strings.
* `Named(String)`: a `TypeDef` among the same contract's types.
* `Dynamic`: any value, unchecked.
* `pub fn optional(inner: Type) -> Self`
* `pub fn list(inner: Type) -> Self`
* `pub fn map(values: Type) -> Self`
* `pub fn named(name: impl Into<String>) -> Self`
* `pub fn typed_array(element: TypedElement) -> Self`: `Bytes` for `Uint8`, `Array(element)` for any other.
* `pub fn describe(&self) -> String`: the type as error messages print it, such as `u64`, `list<Server>`, `map<str, i64>`, `array<f64>` and `optional<str>`.

### `Field`

A record member or a method parameter. Serialises its type under the key `type`. `#[non_exhaustive]`.

* `pub name: String`
* `pub ty: Type`
* `pub present: bool`: the key is in every value, so an `Optional` field is `null` when it holds nothing. Omitted from JSON when `false`.
* `pub server_only: bool`: every string of at least `Taints::SHORTEST` characters an answer holds under the field is marked server only for the request that read it. OpenAPI's `x-sf-server-only: true` and the proto option `(snapfire.fsr.server_only)` set it. Omitted from JSON when `false`.
* `pub limits: Option<Box<Limits>>`: what the field's value satisfies beyond its type. Omitted from JSON when `None`.
* `pub fn new(name: impl Into<String>, ty: Type) -> Self`
* `pub fn present(self, present: bool) -> Self`
* `pub fn server_only(self, server_only: bool) -> Self`
* `pub fn limits(self, limits: Limits) -> Self`: limits that set nothing leave the field with none.

### `Limits`

What a value satisfies beyond its type, by JSON Schema's validation keywords. A limit applies to the kind of value it is about and says nothing of any other. `Debug`, `Clone`, `Default`, `PartialEq`, `Eq`. `#[non_exhaustive]`. A field that is `None` or `false` is left out of JSON.

* `pub min_length: Option<u64>` and `pub max_length: Option<u64>`: a string's length in characters.
* `pub pattern: Option<String>`: a regular expression some part of a string matches, in JavaScript's syntax.
* `pub format: Option<TextFormat>`
* `pub minimum: Option<Bound>` and `pub maximum: Option<Bound>`
* `pub multiple_of: Option<Finite>`: a number that divides the value with nothing left over.
* `pub min_items: Option<u64>` and `pub max_items: Option<u64>`: a list's length.
* `pub unique_items: bool`: no two items of a list are equal.
* `pub items: Option<Box<Limits>>`: the limits on each item of a list.
* `pub fn is_empty(&self) -> bool`: no limit is set.

### `Bound`, `Finite` and `TextFormat`

* `pub struct Bound { pub value: Finite, pub exclusive: bool }`: one end of a number's range. `exclusive` leaves the end itself out. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.
* `pub struct Finite`: a finite number. Two are equal when they are the same bits. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.
* `pub fn Finite::new(value: f64) -> Option<Self>`: `None` for a NaN or an infinity.
* `pub fn Finite::get(self) -> f64`
* `pub enum TextFormat { Email, Uri, Uuid, Date, DateTime }`: what a string is besides text, by JSON Schema's `format` names. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`. `#[non_exhaustive]`.
* `pub fn TextFormat::named(name: &str) -> Option<Self>`: `email`, `uri`, `uuid`, `date` and `date-time`. Any other name is `None`.
* `pub fn TextFormat::name(self) -> &'static str`

### `Variant`

One arm of a union. The payload serialises under the key `type` and is omitted when absent. `#[non_exhaustive]`.

* `pub tag: String`
* `pub payload: Option<Type>`
* `pub fn unit(tag: impl Into<String>) -> Self`: an arm with no payload.
* `pub fn with(tag: impl Into<String>, payload: Type) -> Self`

### `TypeDef`

What a `Type::Named` resolves to.

* `Record { fields: Vec<Field>, open: bool }`
* `Union { variants: Vec<Variant> }`
* `pub fn record(fields: Vec<Field>) -> Self`: a closed record.
* `pub fn open_record(fields: Vec<Field>) -> Self`: a record whose answers may carry fields it does not declare.

### `Upload`

One file part posted to an action as `multipart/form-data`. `Debug`, `Clone`, `PartialEq`, `Eq`.

* `pub const UPLOAD: &str = "Upload"`: the name a schema gives a part. Every contract defines it.
* `pub struct Upload { pub filename: String, pub content_type: String, pub bytes: Vec<u8> }`: the part as the host received it.
* `Upload::record() -> TypeDef`: the record `UPLOAD` names: `filename` and `content_type` as `Str`, `size` as `I64` and `bytes` as `Bytes`.
* `value(&self) -> Value`: the part as the value a body receives, with a field for each of the record's. The record and the value are made from one list of fields.

### `Types`

* `pub type Types = IndexMap<String, TypeDef>`: a contract's named types, the type of `snapfire_fsr_service::Contract::types`.

### `ContractType`

The `Type` a Rust type crosses the boundary as.

* `fn contract_type() -> Type`
* `fn define(types: &mut Types)`: adds the records the type mentions. Default adds nothing.
* `fn vec_type() -> Type`: the type a `Vec` of this type crosses as. Default is a `List` of `contract_type()`. `u8` answers `Bytes`.

| Rust type | `Type` |
| --- | --- |
| `()` | `Null` |
| `bool` | `Bool` |
| `i8`, `i16`, `i32` | `I32` |
| `u8`, `u16`, `u32` | `U32` |
| `i64`, `isize` | `I64` |
| `u64`, `usize` | `U64` |
| `i128` | `I128` |
| `u128` | `U128` |
| `f32` | `F32` |
| `f64` | `F64` |
| `String`, `str` | `Str` |
| `Dynamic` | `Dynamic` |
| `&T` | `T`'s type |
| `Option<T>` | `Optional` |
| `Vec<u8>` | `Bytes` |
| `Vec<T>` of any other `T` | `List` |
| `HashMap<String, T>`, `BTreeMap<String, T>`, `IndexMap<String, T>` | `Map` |
| `Result<T, ServiceError>` | `T`'s type |

### `define_once`

* `pub fn define_once(types: &mut Types, name: &str, def: TypeDef) -> bool`: defines `name` unless `types` holds it already. `true` when it was new.
* Panics when `types` holds `name` with another definition.

### `FromNativeValue` and `IntoNativeValue`

The conversions between a Rust type and a `Value`.

* `pub trait FromNativeValue: Sized { fn from_native_value(value: Value) -> Option<Self>; }`: implemented for `Value`, `Dynamic`, `ValueMap`, `String`, `PathBuf` (from a string), `bool`, every integer width, `f64`, `Option<T>` and `Vec<T>`. `None` when the value is not the type.
  * `fn vec_from_native_value(value: Value) -> Option<Vec<Self>>`: what `Vec<Self>` reads. Default reads a `Value::Seq`, each item converted. `u8` reads `Value::Bytes` and nothing else.
* `pub trait IntoNativeValue { fn into_native_value(self) -> Value; }`: the same types plus `()`, `f32` and `Result<T, ServiceError>`, whose `Err` is written as its message.
  * `fn vec_into_native_value(items: Vec<Self>) -> Value`: what `Vec<Self>` writes. Default writes a `Value::Seq`. `u8` writes `Value::Bytes`.
* A `Vec<u8>` is bytes in both directions: it writes `Value::Bytes` and reads `Value::Bytes`, a `Uint8Array` a body made or a list of integers from 0 to 255.

### `options`

A settings struct listed for a client key by key. `#[derive(Options)]` from `snapfire_fsr_macros` writes these traits.

* `pub struct options::OptionInfo { pub key: String, pub kind: String, pub default: String, pub min: Option<f64>, pub max: Option<f64>, pub values: Vec<String>, pub description: String }`: one key. It crosses as the record `OptionInfo`, so a tool can answer a list of them.
  * `kind`: `boolean`, `integer`, `number`, `string` or `array`.
  * `default`: a string as it is, a whole number without a fraction, anything else as JSON and empty for `null`.
* `pub trait options::Options { fn options() -> Vec<OptionInfo>; }`: the keys of a settings struct.
* `pub trait options::OptionKind { fn kind() -> &'static str; fn values() -> Vec<String>; }`: the kind a field's type lists as and the values it takes when they are a fixed set. Implemented for `bool`, every integer width, `f32`, `f64`, `String`, `&str`, `char`, `Option<T>` as `T` and `Vec<T>` as `array`. The derive implements it for a unit enum.
* `#[option(values = function)]` on a field takes its values from a function answering anything that displays.
* `options::serialized<T: Serialize>(value: &T) -> serde_json::Map<String, serde_json::Value>`, `options::default_text(value: Option<&serde_json::Value>) -> String` and `options::choices(list: &str) -> Vec<String>`: what the derive's code calls.

### `files`

Writing a tool's files without replacing what is there. It uses only the standard library, so an engine crate can use it without the host.

* `pub enum files::Numbering { Spaced, Dashed }`: `Spaced` names a taken `Jump.wav` `Jump 2.wav`, from 2. `Dashed` names a taken `hero.avif` `hero-1.avif`, from 1. A name with no extension is numbered at its end.
* `files::free_path(path: &Path, numbering: Numbering) -> PathBuf`: `path` when nothing is there, else the first free numbered name. A file or a folder counts as taken.
* `files::write_new(path: &Path, bytes: &[u8], numbering: Numbering) -> Result<PathBuf, String>`: writes at `path` or the first free numbered name and answers where. Each name is created only when nothing is there, so a file made between the check and the write is not replaced. An error names the path.
* `files::taken<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) -> Vec<PathBuf>`: the paths something is already at, in order: what a write of all of them would replace.

## 12. The Request Context

The fields of the context a body receives and the kinds of body that receive it, in `snapfire_fsr_core::context`.

### `Access`

How a body may read a field. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

* `pub enum Access { Whole, Key, KeyOrWhole, WholeOrPath, Calls }`: `Whole` is a value, such as `locale`. `Key` is one key at a time, such as `session.cart`. `KeyOrWhole` is either, such as `params` and `params.id`. `WholeOrPath` is a value or a path under it, such as `identity.subject`. `Calls` is a method call alone, such as `services.shop.list()`.
* `pub fn whole(self) -> bool`: whether the field is a value on its own.
* `pub fn keyed(self) -> bool`: whether the field is read one key at a time.

### `ContextField`

A field of the request context. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Hash`.

* `pub enum ContextField { Params, Query, Path, Session, Identity, Locale, Locales, Host, Origin, Address, Config, Services, Native, Now, Headers, Cookies, Response }`
* `pub const ALL: &'static [ContextField]`: every field, in the order the `Ctx` interface declares them.
* `pub fn name(self) -> &'static str`: the name a body reads the field by.
* `pub fn from_name(name: &str) -> Option<ContextField>`
* `pub fn access(self) -> Access`
* `pub fn ties(self) -> Ties`: what reading the field ties a body's answer to.
* `pub fn mocked(self) -> bool`: whether a test's `ctx({ ... })` may set the field.
* `pub fn ty(self) -> Ty`: the field's type as the `Ctx` interface declares it.
* `pub fn doc(self) -> &'static str`: the comment the `Ctx` interface carries above the field. Empty for a field that has none.

### `Ties`

What reading a field ties a body's answer to. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

* `pub enum Ties { Nothing, Route, Visitor, Request, Call }`: `Nothing` is a field that is the same on every request. `Route` is the route the request matched, which a prerendered page has one of. `Visitor` is one answer for every request with no identity. `Call` is whatever the method the body calls reads.

### `ctx_members`

* `pub fn ctx_members() -> String`: the members of the `Ctx` interface, one line per field under its comment.
* `pub const EXCHANGE_TYPES: &str`: the declarations of `RequestHeaders`, `Cookie`, `CookieInit`, `Cookies` and `ResponseHead`, the types the `headers`, `cookies` and `response` fields name.
* `pub const COOKIE_OPTIONS: [&str; 8]`: the keys `cookies.set` reads beside `name` and `value`.

### `field_names`, `mock_keys` and `test_imports`

The lists the documents carry between `<!-- fsr:<name> -->` and `<!-- /fsr:<name> -->`, which the crate's `context` test compares with the tables. `FSR_WRITE_REFERENCE=1` has that test rewrite a stale one.

* `pub fn field_names() -> String`: the names of the context's fields as a sentence lists them. Carried as `context-fields`.
* `pub fn mock_keys() -> String`: the keys a test's `ctx({ ... })` takes. Carried as `test-context`.
* `pub fn test_imports() -> String`: what a body test may import, one part for each kind of body a test runs. Carried as `test-imports`.

### `listed`

* `pub fn listed(names: &[&str], last: &str) -> String`: the names as a sentence lists them, each in backticks with `last` before the final one, as `` `a`, `b` and `c` `` for `and`. A message that says what is taken writes its list with it.

### `DEFAULT_LOCALE`

* `pub const DEFAULT_LOCALE: &str`: `en`, the locale of a request when the application configures none. A body reads it as `locale` under a context nothing resolved a locale for, such as a terminal program's.

### `SCHEMES`

* `pub const SCHEMES: &[&str]`: the schemes a theme answers, `light` and `dark`, each written as `<html data-sf-scheme>`. The host refuses any other and the `Scheme` type of the host module is written from the list.
* `pub fn scheme_type() -> String`: that type, `"light" | "dark"`.

### `RequestField`

A field of the request line a middleware reads as `request`. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Hash`.

* `pub enum RequestField { Method, Path, Search, Payload, Site, Headers }`
* `pub const ALL: &'static [RequestField]`: every field, in the order the `RequestLine` interface declares them.
* `pub fn name(self) -> &'static str`
* `pub fn from_name(name: &str) -> Option<RequestField>`
* `pub fn written(self) -> Written`
* `pub fn ty(self) -> Ty`: the field's type as the `RequestLine` interface declares it.
* `pub fn doc(self) -> &'static str`: the comment the interface carries above the field, empty for a field that has none.
* The host writes one entry for each row and `next` reads `Path` and `Search` from a line handed back to it.

### `Written`

Whether a test's `ctx({ request: { ... } })` writes a field of the request line. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

* `pub enum Written { Always, Maybe, Never }`: `Always` is a field the test names, the method and the path. `Maybe` is one it may leave out. `Never` is one the host works out from the rest, the payload.

### `request_line_members` and `mock_request_type`

* `pub fn request_line_members() -> String`: the members of the `RequestLine` interface, one line per field under its comment.
* `pub fn mock_request_type() -> String`: the type of the `request` a test writes, with a `Maybe` field optional and a `Never` field left out.
* `pub fn request_fields() -> String` and `pub fn mock_request_fields() -> String`: the two lists as a sentence writes them, which `cli/README.USAGE.md` carries between marks.

### `BodyKind`

A kind of body: what file and export it is read from, the one value it is given beside the context and what it may do. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `Hash`.

* `pub enum BodyKind { Loader, Meta, Store, Defaults, Paths, Action, Handler, Middleware, Theme, Images }`
* `pub const ALL: &'static [BodyKind]`
* `pub fn mocked() -> Vec<Extra>`: the values a test's `ctx({ ... })` holds for the kinds a test runs, each once.
* `pub fn label(self) -> &'static str`: the kind as a message names it, with its article, such as `an action`.
* `pub fn ctx(self) -> &'static str`: the name of the kind's context type. `Ctx` for a kind given the context and nothing else.
* `pub fn route(self) -> bool`: whether a body of the kind belongs to one route, so its context type takes the route.
* `pub fn tested(self) -> bool`: whether a body test may import and run the kind.
* `pub fn files(self) -> &'static [&'static str]`: the files that hold the kind, each without its extension.
* `pub fn exports(self) -> Exports`
* `pub fn extra(self) -> Option<Extra>`: `data` for a meta, a store and a defaults. `input` for an action and a handler. `request` for a middleware. `theme` for a theme.
* `pub fn value(self) -> bool`: whether the export may be a plain value in place of a function. True for a meta.
* `pub fn extends(self) -> bool`: whether the body may call `session.extend`. True for an action, a handler and a middleware.
* `pub fn redirects(self) -> bool`: whether the body may call `redirect` and `notice`. True for an action and a handler.
* `pub fn next(self) -> bool`: whether the body is given `next`. True for a middleware.
* `pub fn without(self) -> &'static [ContextField]`: the context fields the host has nothing to fill for the kind. `params` and `query` for an action. `params` and `response` for a middleware.
* `pub fn has(self, field: ContextField) -> bool`: whether the kind's context has `field`.
* `pub fn sets_cookies(self) -> bool`: whether the body may set and delete a cookie. The kinds `extends` is true for.
* `pub fn at_root(self) -> bool`: whether the kind's one file sits at the top of the application and not under the routes. True for a middleware and a theme.
* `pub mod context::route_files`: the names of the files a build reads in a route's directory and at the top of an application. `PAGE`, `LAYOUT`, `NOT_FOUND` and `LOADING` are component files without their extension. `PAGE_LOADER`, `LAYOUT_LOADER`, `ACTIONS`, `HANDLER`, `MIDDLEWARE` and `THEME` are whole names. `LOADER_ENDING` is what a loader's name ends with, `.loader.ts`.
* `pub fn names_file(name: &str) -> bool`: whether `name`, a file's name with its extension, is one a kind lists in `files` as a `.ts` file.
* `pub fn root_files() -> Vec<String>`: the files a build reads at the top of an application, `middleware.ts` and `theme.ts`. The generated `tsconfig.json` includes each one the application has.

### `Extra`

The value a kind of body is given beside the context. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

* `pub struct Extra { pub name: &'static str, pub ty: Ty, pub param: Option<&'static str>, pub mocked: bool }`: `name` is what the body reads it by. `param` is the type parameter of the kind's context type that `ty` names, as the type declares it, such as `Input = void`. `mocked` says a test's `ctx({ ... })` holds the value under `name`. A value that is not held is written in the call.

### `Exports`

The exports of a file that are bodies of one kind. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

* `pub enum Exports { Named(&'static [&'static str]), Any }`: `Named` is read from the first of its names the file exports. `Any` is every export.
* `pub fn names(self, name: &str) -> bool`: whether an export called `name` is a body of the kind.

### `HANDLER_METHODS`

* `pub const HANDLER_METHODS: [&str; 5]`: `GET`, `POST`, `PUT`, `PATCH` and `DELETE`, the methods a `route` file exports a handler for.

## 13. The Names of a Body Test

The names a body test writes, each in one table, in `snapfire_fsr_core::testing`. `fsr test` reads what it takes from the rows and the generated testing module declares it from the same rows. Each enum is `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq` and `Hash` and has `ALL`, `name` and `from_name`.

### `Declaration`

What a test file declares at its top or inside a `describe`.

* `pub enum Declaration { Test, It, Xit, Xtest, Fit, Describe, Xdescribe, Fdescribe, BeforeAll, AfterAll, BeforeEach, AfterEach }`
* `pub const ALL: &'static [Declaration]`
* `pub fn name(self) -> &'static str`
* `pub fn from_name(name: &str) -> Option<Declaration>`
* `pub fn declares(self) -> Declares`
* `pub fn asks(self) -> Asks`

### `Declares` and `Asks`

* `pub enum Declares { Test, Group, Hook { before: bool, all: bool } }`: what a declaration makes. `Group` is a `describe`. A hook runs before or after the tests of its group, once for `all` or around each one.
* `pub enum Asks { Run, Skip, Only }`: how a declaration asks to run when no modifier says otherwise. `xit`, `xtest` and `xdescribe` ask `Skip`. `fit` and `fdescribe` ask `Only`.

### `Modifier`

What a `test` and a `describe` take between their name and the call, in any order, as `test.concurrent.skip(...)` writes two.

* `pub enum Modifier { Skip, Only, Concurrent, Sequential }`
* `pub const ALL: &'static [Modifier]`
* `pub fn name(self) -> &'static str`
* `pub fn from_name(name: &str) -> Option<Modifier>`
* `each` and a test's `todo` are not rows. The test lowerer reads them apart.

### `MockMethod`

A method of a mock function.

* `pub enum MockMethod { ReturnValue, ReturnValueOnce, ResolvedValue, ResolvedValueOnce, RejectedValue, RejectedValueOnce, Implementation, ImplementationOnce, Clear, Reset, Restore }`
* `pub const ALL: &'static [MockMethod]`
* `pub fn name(self) -> &'static str`: the method as a test writes it, `mockReturnValue` for `ReturnValue`.
* `pub fn from_name(name: &str) -> Option<MockMethod>`
* `pub fn act(self) -> MockAct`

### `MockAct`

What a method of a mock function does to it. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`.

* `pub enum MockAct { Returns { once: bool }, Fails { once: bool }, Calls { once: bool }, Clears { reset: bool } }`
* `once` is true for a method that answers the next call alone. `reset` is true for `mockReset` and `mockRestore`, which forget the function's answers with its calls.

### `AssertMethod`

A method of `assert`.

* `pub enum AssertMethod { Ok, Equal, Match, Rejects, Throws }`
* `pub const ALL: &'static [AssertMethod]`
* `pub fn name(self) -> &'static str`
* `pub fn from_name(name: &str) -> Option<AssertMethod>`
* `pub fn runs(self) -> bool`: true for `Rejects` and `Throws`, which read a run and are awaited.

### `ExpectHelper`

A helper of `expect` that stands for a kind of value inside an expected one, as `expect.any(String)` does.

* `pub enum ExpectHelper { Any, Anything, ObjectContaining, ArrayContaining, StringContaining, StringMatching, CloseTo }`
* `pub const ALL: &'static [ExpectHelper]`
* `pub fn name(self) -> &'static str`
* `pub fn from_name(name: &str) -> Option<ExpectHelper>`
* `pub fn negated(self) -> bool`: whether `expect.not` has the helper too. True for the two containing helpers and the two string helpers.

### `AnyOf`

A type `expect.any` takes, by the name of its constructor.

* `pub enum AnyOf { String, Number, BigInt, Boolean, Array, Object, Date, Map, Set, Error, RegExp }`
* `pub const ALL: &'static [AnyOf]`
* `pub fn name(self) -> &'static str`
* `pub fn from_name(name: &str) -> Option<AnyOf>`
* `pub fn holds(self, value: &Value) -> bool`: whether `value` is what the constructor makes, as the value model holds it. An integer is both a `Number` and a `BigInt`. `Object` is what `typeof` calls an object, `null` among them.

### `TraceField`

A field of `c.trace`, what a body test reads back of what a body did.

* `pub enum TraceField { Calls, Session, Redirect, Notice, Next }`
* `pub const ALL: &'static [TraceField]`
* `pub fn name(self) -> &'static str`
* `pub fn from_name(name: &str) -> Option<TraceField>`
* `fsr test` builds a context's trace with one entry for each row.

### `modified_type`, `mock_function_members`, `assert_object` and `any_of_type`

What the generated testing module declares from the rows.

* `pub fn modified_type() -> String`: the `Modified` type, which gives a `test` or a `describe` every modifier.
* `pub fn modifier_list() -> String`: the modifiers as the constant a spec's runtime walks. `client/src/testing.ts` carries it and `modified_type` between two marks.
* `pub fn mock_function_members() -> String`: the methods of the `MockFunction` interface, one line each.
* `pub fn assert_object() -> String`: the `assert` object, one method per row.
* `pub fn any_of_type() -> String`: the type of what `expect.any` takes, the constructor of every row of `AnyOf`.
* `pub fn trace_interface() -> String`: the `Trace` interface, one member per row of `TraceField`.
* `pub fn expect_helper_members() -> String`: the helpers of the `Expect` interface, one line each, with the ones `expect.not` has under `not`.

### `any_types`

The lists a sentence writes, which the documents carry between marks and a refusal names.

* `pub const BODY_TEST_ENDING: &str`: what a body test's file name ends with, `.test.ts`.
* `pub const BODY_TEST_MODULE: &str`: the module a body test imports its helpers from, `@snapfire/fsr/testing`.
* `pub const SPEC_MODULE: &str`: the module a spec imports its helpers from, `@snapfire/fsr/client/testing`. The lowerer, the runner, the generated `tsconfig.json`, the linter and `fsr migrate` read the two names from here.
* `pub fn any_types() -> String`: the types `expect.any` takes.
* `pub fn declarations(last: &str) -> String`: the declarations a test file takes, with `last` before the final one.
* `pub fn modifiers() -> String`: the modifiers a `test` and a `describe` take.
* `pub fn assert_methods() -> String`: the methods of `assert`.
* `pub fn expect_helpers() -> String` and `pub fn negated_helpers() -> String`: the helpers of `expect` and the ones `expect.not` has.
* `pub fn trace_fields() -> String`: the fields of `c.trace`.
* `pub enum MockField`: a field of what a test's `ctx({ ... })` takes: `session`, `host`, `path`, `locale`, `origin`, `config`, `services`, `native`, `input`, `request`, `params`, `query`, `identity` and `locales`. It has `ALL`, `name` and `from_name` as the other tables do.
* `pub enum Dialect { Body, Spec }`: the two kinds of test.
* `MockField::ty(self, dialect: Dialect) -> Option<String>`: the field's TypeScript type in that kind of test, `None` when it has no such field. `MockField::doc(self, dialect: Dialect) -> &'static str` is its comment.
* `pub fn mock_interface(dialect: Dialect) -> String`: `export interface Mock` as that kind of test declares it. `pub fn mock_fields(dialect: Dialect) -> Vec<MockField>` lists its fields.

## 14. Module Specifiers

### specifier

What a module specifier names and which key of an import map answers it. `snapfire_fsr_core::specifier`.

* `pub fn is_bare(specifier: &str) -> bool`: whether `specifier` names a package or an alias. A relative one starts with `.` and an absolute one with `/`.
* `pub fn names_module(specifier: &str, module: &str) -> bool`: whether `specifier` names `module` or a path inside it. `react/jsx-runtime` names `react` and `reactive` does not.
* `pub fn package_of(specifier: &str) -> &str`: the package a bare specifier names, as npm cuts it: `@scope/name` of `@scope/name/sub` and `name` of `name/sub`.
* `pub fn is_prefix_key(key: &str) -> bool`: whether an import map's `key` stands for every specifier that starts with it, which a key ending in `/` does.
* `pub fn import_key<'k>(keys: impl IntoIterator<Item = &'k str>, specifier: &str) -> Option<&'k str>`: the key of an import map that answers `specifier`: the key equal to it, else the longest prefix key it starts with.

### pattern

A route pattern such as `/posts/{id}` or `/docs/{*rest}` and the directory names under `routes/` it is made from. `snapfire_fsr_core::pattern`.

* `pub enum Segment<'p> { Fixed(&'p str), Param(&'p str), Rest(&'p str) }`: one segment of a pattern. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`. `Display` writes it as a pattern has it: the text, `{name}` or `{*name}`.
* `Segment::of(segment: &str) -> Segment`: what the text between two slashes of a pattern is.
* `Segment::of_dir(name: &str) -> Option<Segment>`: what a directory under `routes/` adds to a pattern. `[id]` is a parameter, `[...rest]` the rest of a path and any other name is itself. `None` for a `(group)`.
* `param(self) -> Option<&str>`: the parameter the segment names.
* `pub fn segments(pattern: &str) -> impl Iterator<Item = Segment<'_>>`: the segments of a pattern in order. `/` has none.
* `pub fn has_params(pattern: &str) -> bool`: whether the pattern names more than one path.
* `pub fn after_rest(pattern: &str) -> Option<(&str, &str)>`: the pattern split after its `{*rest}` segment, when anything follows it.
* `pub fn id_part(name: &str) -> String`: what a directory adds to a route's id: `$id` for a parameter, the name for a group and the name with each `.` as `~` for any other.

## 15. Error Handling

Everything outside `ext`, `json`, `lock`, `Dynamic` and `ModuleId` parsing is infallible.

### `FailureKind`

The failure kinds a UI renders: one per 4xx and 5xx status the IANA HTTP status code registry assigns, 418 aside, 39 in all. `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`. `#[non_exhaustive]`.

* `Invalid` is 400, `Unavailable` 503 and `Timeout` 504.
* Every other kind is named after its status in snake case, such as `Forbidden` `forbidden` 403, `TooManyRequests` `too_many_requests` 429 and `BadGateway` `bad_gateway` 502. The [runtime reference](../runtime/API_REFERENCE.md) lists every kind under Error Handling.
* `pub const ALL: &'static [FailureKind]`: every kind, in status order.
* `pub fn as_str(&self) -> &'static str`
* `pub fn http_status(&self) -> u16`
* `pub fn from_name(name: &str) -> Option<FailureKind>`: the kind `as_str` spells.
* `pub fn from_status(status: u16) -> FailureKind`: the status's own kind, else `Invalid` for any other 4xx and `Internal` for anything else.
* `pub fn is_client_error(&self) -> bool`: a 4xx.
* `pub fn is_server_error(&self) -> bool`: a 5xx.
* At `snapfire_fsr_core::ext::FailureKind`. `snapfire_fsr_runtime` re-exports it at its root.

### `Fail`

What an extension call and the argument helpers fail with. `Debug`, `Clone`, `PartialEq`, `std::error::Error`. `#[non_exhaustive]`.

* `pub kind: FailureKind`
* `pub message: String`
* `pub thrown: Option<Box<Value>>`: what a `throw` threw, which a `catch` binds.
* `pub call: Option<String>`: the service call that raised it, `service.method`.
* `pub fn new(kind: FailureKind, message: impl Into<String>) -> Fail`
* `pub fn internal(message: impl Into<String>) -> Fail`: kind `Internal`.
* `pub fn with_thrown(self, value: Value) -> Fail`
* `pub fn with_call(self, call: impl Into<String>) -> Fail`
* `Display`: `{kind}: {message}`, the kind as `as_str` spells it.

### `ServiceError`

What a service call fails with. `Debug`, `Clone`, `std::error::Error`. `#[non_exhaustive]`.

* `pub kind: FailureKind`
* `pub service: String`
* `pub method: String`
* `pub message: String`
* `pub fn new(kind: FailureKind, service: impl Into<String>, method: impl Into<String>, message: impl Into<String>) -> Self`
* `Display`: `{service}.{method} failed ({kind}): {message}`, the kind as `as_str` spells it.
* At `snapfire_fsr_core::ext::ServiceError`. `snapfire_fsr_runtime` re-exports it at its root.

### `ParseModuleIdError`

Returned by `<ModuleId as FromStr>::from_str` for a string with no `#`, an empty path or an empty export. `Debug`, `Clone`, `PartialEq`, `Eq`, `std::error::Error`.

* `pub struct ParseModuleIdError`
* `Display`: ``module id must be `path#export` with a non-empty path and export``.
* At `snapfire_fsr_core::module_id::ParseModuleIdError`. The crate root re-exports `ModuleId` only.

### `ParseFunctionIdError`

Returned by `<FunctionId as FromStr>::from_str` for a string with no `@` or `#`, an empty module or path or a fingerprint that is not sixteen hex digits. `Debug`, `Clone`, `PartialEq`, `Eq`, `std::error::Error`.

* `pub struct ParseFunctionIdError`
* At `snapfire_fsr_core::module_id::ParseFunctionIdError`. The crate root re-exports `FunctionId` only.

### `DynamicError`

Returned by `Dynamic::from_serde`, `to_serde` and `to_json`. `Debug`, `Clone`, `PartialEq`, `Eq`, `std::error::Error`.

* `pub struct DynamicError(pub String)`
* `Display`: the message.

### `Unwritable`

Returned by `json::stringify` and `json::to_json`. `Debug`, `Clone`, `PartialEq`, `Eq`, `std::error::Error`.

* `pub struct Unwritable(pub String)`: a value plain JSON has no form for under the rule given, such as an integer under `Integers::Refuse`.
* `Display`: the message.

### `OnceError`

Returned by `lock::once`. `Debug`. `Display` is the inner error's. It is `std::error::Error` when `E` is `Debug + Display`.

* `pub enum OnceError<E> { Io(io::Error), Setup(E) }`: `Io` when the lock or the marker failed. `Setup` when `setup` did.
* A failed setup records nothing, so the next caller runs it again.
