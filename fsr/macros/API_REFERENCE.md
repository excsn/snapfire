# API Reference: snapfire_fsr_macros

The attributes and the derive that give a lowered TypeScript body Rust to call.

## Contents

* [1. Native Modules](#1-native-modules)
  * [native](#native)
  * [tool](#tool)
* [2. Services](#2-services)
  * [service](#service)
  * [cache](#cache)
  * [writes](#writes)
* [3. Records](#3-records)
  * [Record](#record)
  * [Options](#options)
* [4. Error Handling](#4-error-handling)
  * [Compile Errors](#compile-errors)
  * [Call Failures](#call-failures)

## 1. Native Modules

### native

* `#[native]` on `impl Type { ... }`: emits the block unchanged and implements `snapfire_fsr_runtime::Native` for `Type`.
* `#[native(name = "catalog")]`: the module's name. Without it the name is `Type` in snake case, `SizeCatalog` as `size_catalog`. `Native::name` answers it and `fsr build` writes it into `generated/native.d.ts` and `generated/tools.json`.
* `Native::methods` answers the `pub` methods by the name a body calls them under.
* `Native::call(&self, method, args: ValueMap) -> BoxFuture<'static, Result<Value, ServiceError>>` and `Native::call_sync(...) -> Option<Result<Value, ServiceError>>` dispatch on the method's name camelCased, `fetch_count` as `fetchCount`.
* Each `pub` method is callable; any other is not. Every method takes `&self`.
* Each argument is read from `args` under its parameter's name camelCased, through `snapfire_fsr_runtime::FromNativeValue`. The return value is encoded through `IntoNativeValue`; `()` answers `Value::Null`.
* A `Vec<u8>` argument or return is a `Uint8Array` in TypeScript. A `Vec` of anything else is an array.
* A `fn` answers synchronously; an `async fn` answers a promise.
* `Type` must be `Clone + Send + Sync + 'static` (`snapfire_fsr_runtime::CallState`).
* Registered with the host builder's `native_module(Arc::new(value))` under its name. `native(name, Arc::new(value))` takes the same name. A body calls it as `ctx.native.<name>.<method>({ ... })`.
* A method named `then` is refused, since TypeScript would read the module as a promise.
* Dependencies of the crate using it: `snapfire_fsr_runtime`, `snapfire_fsr_core`.

### tool

* `#[tool]` or `#[tool(read_only)]`, `#[tool(destructive)]`, `#[tool(idempotent)]` or `#[tool(destructive, idempotent)]` on a `pub` method of a `#[native]` block: emits the method unchanged.
* `fsr build` reads the mark, the method's doc comment and its signature into `generated/tools.json`, which the host serves over MCP, AppleScript, Shortcuts and the command line.
* Any other flag is a compile error. So is `read_only` with `destructive`.

## 2. Services

### service

* `#[service]` on `impl Type { ... }`: emits the block unchanged and implements `snapfire_fsr_service::Transport` and `snapfire_fsr_service::DeclaredService` for `Type`.
* `DeclaredService::NAME`: `Type`'s name in snake case, `Fleet` as `fleet`.
* `DeclaredService::contract() -> Contract`: one method per `pub` fn, named camelCased, its parameters as fields and its return as the type; one record per `Record` the signatures name.
* Adds `<Type as DeclaredService>::contract` to `snapfire_fsr_service::LINKED`, the table a binary writes when started with `FSR_CONTRACT_OUT` set.
* `Transport` answers a `Call` by its method name, each argument decoded from `call.args` under its parameter's name camelCased.
* A return of `Result<T, ServiceError>` declares `T` and fails the call with the error. Any other return cannot fail.
* A parameter of type `snapfire_fsr_service::Caller` is filled from the call and is not in the contract. At most one per method.
* Argument and return types implement `snapfire_fsr_service::ContractType`: the scalars, `String`, `Option`, `Vec`, string-keyed maps and `Record`.
* A `Vec<u8>` is `Type::Bytes`, a `Uint8Array` in TypeScript. A `Vec` of anything else is a `Type::List`.
* `Type` must be `Clone + Send + Sync + 'static`.
* Registered with the host builder's `service(Arc::new(value))`; a body calls it as `ctx.services.<NAME>.<method>({ ... })`.
* Dependencies of the crate using it: `snapfire_fsr_service`, `snapfire_fsr_runtime`, `snapfire_fsr_core`.

### cache

* `#[cache(ttl = "<duration>", tags = ["<tag>", ...], scope = "private" | "shared" | "subject", stale = "<duration>")]` on a `pub` method of a `#[service]` block: the method's `Method::cached` policy. `ttl` is required; each tag is a string literal.
* Removed from the emitted method.

### writes

* `#[writes("<tag>", ...)]` on a `pub` method of a `#[service]` block: the tags a call invalidates, `Method::writes`.
* Removed from the emitted method.

## 3. Records

### Record

* `#[derive(Record)]` on a struct with named `pub` fields and no type parameters: implements `IntoNativeValue`, `FromNativeValue` and `ContractType` from `snapfire_fsr_core::record`.
* Dependencies of the crate using it: `snapfire_fsr_core`.
* Each field is keyed by its name camelCased unless `#[record(name = "<key>")]` names it.
* An `Option` field is written as `null` on `None`. `#[record(optional)]`, on an `Option` field only, leaves the key out on `None` instead.
* `#[derive(Record)]` on an enum with no type parameters: a union, one arm per variant, written as `Value::Variant` and declared in TypeScript as `{ tag: "<tag>" }` or `{ tag: "<tag>"; payload: <type> }`.
* Each variant is tagged by its name with the first letter lowered, so `CreatedAt` is `createdAt`, unless `#[record(name = "<tag>")]` on the variant names it.
* A unit variant has no payload. A tuple variant with one field carries that value. A variant with named fields carries a record named for the enum and the variant, `OrderSorted` for `Order::Sorted { .. }`, whose fields follow the struct rules.

### Options

* `#[derive(Options)]` on a struct with named fields that implements `Serialize` and `Default`: implements `snapfire_fsr_core::options::Options`, one `OptionInfo` per field serde writes.
* Dependencies of the crate using it: `snapfire_fsr_core` and `serde`.
* Each key is the field's serde name: `#[serde(rename = "...")]`, else the struct's `rename_all` applied, else the field name. A field with `#[serde(skip)]` or `skip_serializing` is left out. `#[serde(flatten)]` is a compile error.
* The kind is the field type's `OptionKind`. The default is the field in `Default::default()` serialized. The description is the field's `///` lines joined with spaces.
* `#[option(min = n, max = n)]` gives a range, `#[option(choices = "a, b")]` the values a string takes, `#[option(values = function)]` takes them from a function answering anything that displays and `#[option(skip)]` leaves the field out. `choices` and `values` together are a compile error. Without `choices` the values are the field type's `OptionKind` values, so an enum field lists its variants.
* `#[derive(Options)]` on an enum of unit variants: implements `OptionKind` as a `string` whose values are the variants' serde names, under `rename` and `rename_all`.

## 4. Error Handling

### Compile Errors

Each is reported at the item that breaks the rule:

* `` a native method takes `&self` ``, `` a service method takes `&self` ``
* `` a native method named `then` makes TypeScript read its module as a promise; give it another name ``
* `` `#[native]` takes `name = "..."` and nothing else ``
* `a native method's argument must be a plain name`, `a service method's argument must be a plain name`
* `` a service method takes `Caller` once ``
* `` a service is an `impl` of a named type ``
* `` a cache or writes policy sits on a `pub` method; a private one is not in the contract ``
* `a cache without a ttl`, `a tag is a string literal`
* `` a scope of `<scope>`; it is `private`, `shared` or `subject` ``, `` `cache` takes `ttl`, `tags`, `scope` and `stale` ``
* `` a record field takes `name = "..."` and `optional` ``, `` a record variant takes `name = "..."` ``
* `a record is a struct or an enum`, `a record's fields are named`, `a record variant carries one value or named fields`, `` two variants are tagged `<tag>` ``, `` a record's fields are all `pub`; a private field cannot cross ``, `a record has no type parameters`
* `` `optional` is for an `Option` field, whose key it leaves out on `None` ``
* A type that is not `Clone`, `Send`, `Sync` and `'static` is refused at the impl. A type outside the value model is refused where `ContractType` or `FromNativeValue` is not implemented.

### Call Failures

* A method name the block does not declare: `FailureKind::NotFound`.
* An argument missing or not of the declared type: `FailureKind::Invalid`, the message naming its key.
* A `Result` method's `Err`: the call's failure as returned.
