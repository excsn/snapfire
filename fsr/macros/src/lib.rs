//! `#[native]` on an `impl` block: the methods a body may reach as
//! `ctx.native.<name>.<method>()`; `#[tool]` on one of them offers it to AI clients, AppleScript, Shortcuts and the command line too. `#[service]` on an `impl` block: a service
//! a body calls as `ctx.services.<name>.<method>()`, served in process, its
//! contract written from the signatures. `#[derive(Record)]` on a struct or
//! an enum: a record or a union either may name.
//!
//! Each attribute writes its dispatcher and nothing else. The `impl` block is
//! emitted unchanged, so the methods stay ordinary Rust and a module composes
//! with another by holding it and calling it directly. Only what the block
//! declares `pub` crosses; everything else stays private.

use proc_macro::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{FnArg, ImplItem, ItemImpl, Pat, ReturnType, parse_macro_input};

/// A method the dispatcher answers: its Rust name, the name a body calls it
/// by, its arguments and whether it suspends.
struct Method {
  ident: syn::Ident,
  wire: String,
  args: Vec<(syn::Ident, String)>,
  /// Whether each of `args` is required: false for an `Option`, the test `fsr build` declares the argument optional by.
  required: Vec<bool>,
  /// The keys of the arguments typed `PathBuf`, alone or inside an `Option` or a `Vec`.
  paths: Vec<String>,
  is_async: bool,
  returns_unit: bool,
}

#[proc_macro_attribute]
pub fn native(attr: TokenStream, item: TokenStream) -> TokenStream {
  let block = parse_macro_input!(item as ItemImpl);
  let ty = &block.self_ty;
  let mut named: Option<syn::LitStr> = None;
  let reader = syn::meta::parser(|meta| {
    if meta.path.is_ident("name") {
      named = Some(meta.value()?.parse()?);
      Ok(())
    } else {
      Err(meta.error("`#[native]` takes `name = \"...\"` and nothing else"))
    }
  });
  parse_macro_input!(attr with reader);
  let module_name = match (&named, &**ty) {
    (Some(lit), _) => lit.value(),
    (None, syn::Type::Path(p)) => match p.path.segments.last() {
      Some(last) => snake(&last.ident.to_string()),
      None => return err(ty, "`#[native]` goes on an `impl` of a named type"),
    },
    (None, _) => return err(ty, "`#[native]` goes on an `impl` of a named type"),
  };

  let mut methods = Vec::new();
  for item in &block.items {
    let ImplItem::Fn(f) = item else { continue };
    if !matches!(f.vis, syn::Visibility::Public(_)) {
      continue;
    }
    let mut args = Vec::new();
    let mut required = Vec::new();
    let mut paths = Vec::new();
    let mut takes_self = false;
    for arg in &f.sig.inputs {
      match arg {
        FnArg::Receiver(_) => takes_self = true,
        FnArg::Typed(typed) => {
          let Pat::Ident(name) = &*typed.pat else {
            return err(typed, "a native method's argument must be a plain name");
          };
          args.push((name.ident.clone(), camel(&name.ident.to_string())));
          if holds_path(&typed.ty) {
            paths.push(camel(&name.ident.to_string()));
          }
          required.push(!matches!(&*typed.ty, syn::Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Option")));
        }
      }
    }
    if !takes_self {
      return err(&f.sig, "a native method takes `&self`");
    }
    if f.sig.ident == "then" {
      return err(&f.sig.ident, "a native method named `then` makes TypeScript read its module as a promise; give it another name");
    }
    methods.push(Method {
      ident: f.sig.ident.clone(),
      wire: camel(&f.sig.ident.to_string()),
      args,
      required,
      paths,
      is_async: f.sig.asyncness.is_some(),
      returns_unit: matches!(f.sig.output, ReturnType::Default),
    });
  }

  let mut async_arms = Vec::new();
  let mut sync_arms = Vec::new();
  for m in &methods {
    let name = &m.ident;
    let wire = &m.wire;
    let arg_idents: Vec<_> = m.args.iter().map(|(ident, _)| format_ident!("arg_{}", ident)).collect();
    let arg_keys: Vec<_> = m.args.iter().map(|(_, key)| key.clone()).collect();
    let into_value = match m.returns_unit {
      true => quote! { { answered; ::snapfire_fsr_core::Value::Null } },
      false => quote! { ::snapfire_fsr_runtime::IntoNativeValue::into_native_value(answered) },
    };
    if m.is_async {
      async_arms.push(quote! {
        #wire => {
          let this = ::std::sync::Arc::clone(&held);
          #( let #arg_idents = match ::snapfire_fsr_runtime::native_arg(&args, #arg_keys, #wire) {
              Ok(v) => v,
              Err(e) => return ::std::boxed::Box::pin(async move { Err(e) }),
            }; )*
          ::std::boxed::Box::pin(async move {
            let answered = this.#name(#(#arg_idents),*).await;
            Ok(#into_value)
          })
        }
      });
    } else {
      sync_arms.push(quote! {
        #wire => {
          #( let #arg_idents = match ::snapfire_fsr_runtime::native_arg(&args, #arg_keys, #wire) {
              Ok(v) => v,
              Err(e) => return Some(Err(e)),
            }; )*
          let answered = self.#name(#(#arg_idents),*);
          Some(Ok(#into_value))
        }
      });
    }
  }

  let wires: Vec<&String> = methods.iter().map(|m| &m.wire).collect();
  let signature_arms = methods.iter().map(|m| {
    let wire = &m.wire;
    let names = m.args.iter().map(|(_, key)| key);
    let required = &m.required;
    let is_async = m.is_async;
    quote! {
      #wire => {
        const PARAMS: &[::snapfire_fsr_runtime::NativeParam] = &[#(::snapfire_fsr_runtime::NativeParam::new(#names, #required)),*];
        ::std::option::Option::Some(::snapfire_fsr_runtime::NativeSignature::new(PARAMS, #is_async))
      }
    }
  });
  let path_arms = methods.iter().filter(|m| !m.paths.is_empty()).map(|m| {
    let wire = &m.wire;
    let keys = &m.paths;
    quote! { #wire => &[#(#keys),*], }
  });
  let clone = quote_spanned! {ty.span()=> <#ty as ::std::clone::Clone>::clone(self) };
  let state = quote_spanned! {ty.span()=> const _: fn() = || { fn needs<T: ::snapfire_fsr_runtime::CallState>() {} needs::<#ty>(); }; };
  let expanded = quote! {
    #block
    #state

    impl ::snapfire_fsr_runtime::Native for #ty {
      fn call(
        &self,
        method: &str,
        args: ::snapfire_fsr_core::ValueMap,
      ) -> ::snapfire_fsr_runtime::BoxFuture<'static, ::std::result::Result<::snapfire_fsr_core::Value, ::snapfire_fsr_runtime::ServiceError>> {
        let held = ::std::sync::Arc::new(#clone);
        match method {
            #(#async_arms)*
            other => {
              let error = ::snapfire_fsr_runtime::ServiceError::new(
                ::snapfire_fsr_runtime::FailureKind::NotFound,
                "native",
                other,
                ::std::format!("no native method `{}`", other),
              );
              ::std::boxed::Box::pin(async move { Err(error) })
            }
        }
      }

      fn call_sync(
        &self,
        method: &str,
        args: ::snapfire_fsr_core::ValueMap,
      ) -> ::std::option::Option<::std::result::Result<::snapfire_fsr_core::Value, ::snapfire_fsr_runtime::ServiceError>> {
        match method {
          #(#sync_arms)*
          _ => None,
        }
      }

      fn name(&self) -> ::std::option::Option<&'static str> {
        ::std::option::Option::Some(#module_name)
      }

      fn methods(&self) -> ::std::option::Option<&'static [&'static str]> {
        ::std::option::Option::Some(&[#(#wires),*])
      }

      fn signature(&self, method: &str) -> ::std::option::Option<::snapfire_fsr_runtime::NativeSignature> {
        match method {
          #(#signature_arms)*
          _ => ::std::option::Option::None,
        }
      }

      fn paths(&self, method: &str) -> &'static [&'static str] {
        match method {
          #(#path_arms)*
          _ => &[],
        }
      }
    }
  };
  expanded.into()
}

/// Whether `ty` is `PathBuf`, alone or as the type argument of an `Option` or a `Vec`, nested as deep as written.
fn holds_path(ty: &syn::Type) -> bool {
  let syn::Type::Path(path) = ty else { return false };
  let Some(last) = path.path.segments.last() else { return false };
  if last.ident == "PathBuf" {
    return true;
  }
  if last.ident != "Option" && last.ident != "Vec" {
    return false;
  }
  let syn::PathArguments::AngleBracketed(inner) = &last.arguments else { return false };
  inner.args.iter().any(|arg| matches!(arg, syn::GenericArgument::Type(ty) if holds_path(ty)))
}

/// `#[tool]` on a method of a `#[native]` impl: offers it as a tool to AI clients over MCP, to AppleScript and Shortcuts
/// and to the binary's command line. `fsr build` reads the mark, the method's doc comment and its signature into
/// `generated/tools.json`; the method itself is left as it is. `read_only` says
/// it changes nothing; `destructive` that it may delete or overwrite; `idempotent` that calling it again with the same
/// arguments does nothing more.
#[proc_macro_attribute]
pub fn tool(attr: TokenStream, item: TokenStream) -> TokenStream {
  let flags = parse_macro_input!(attr with syn::punctuated::Punctuated::<syn::Ident, syn::Token![,]>::parse_terminated);
  for flag in &flags {
    if !["read_only", "destructive", "idempotent"].contains(&flag.to_string().as_str()) {
      return err(flag, "#[tool] takes read_only, destructive and idempotent");
    }
  }
  let has = |name: &str| flags.iter().any(|f| f == name);
  if has("read_only") && has("destructive") {
    return err(&flags, "a read_only tool is not destructive");
  }
  item
}

/// A service method: its Rust name, the name the contract declares it under,
/// its typed arguments, its return type and the policy its attributes carry.
struct ServiceMethod {
  ident: syn::Ident,
  wire: String,
  args: Vec<(syn::Ident, String, syn::Type)>,
  /// The parameter typed `Caller`, filled from the call rather than the arguments.
  caller: Option<syn::Ident>,
  /// Every parameter in signature order, the caller included.
  order: Vec<syn::Ident>,
  returns: syn::Type,
  returns_result: bool,
  is_async: bool,
  cache: Option<Cache>,
  writes: Vec<String>,
}

struct Cache {
  ttl: String,
  tags: Vec<String>,
  scope: String,
  stale: Option<String>,
}

#[proc_macro_attribute]
pub fn service(_attr: TokenStream, item: TokenStream) -> TokenStream {
  let mut block = parse_macro_input!(item as ItemImpl);
  let ty = block.self_ty.clone();
  let syn::Type::Path(path) = &*ty else {
    return err(&ty, "a service is an `impl` of a named type");
  };
  let Some(type_name) = path.path.segments.last().map(|s| s.ident.to_string()) else {
    return err(&ty, "a service is an `impl` of a named type");
  };
  let name = snake(&type_name);

  let mut methods = Vec::new();
  for item in &mut block.items {
    let ImplItem::Fn(f) = item else { continue };
    let (cache, writes) = match take_policy(&mut f.attrs) {
      Ok(policy) => policy,
      Err(e) => return e.to_compile_error().into(),
    };
    if !matches!(f.vis, syn::Visibility::Public(_)) {
      if cache.is_some() || !writes.is_empty() {
        return err(&f.sig, "a cache or writes policy sits on a `pub` method; a private one is not in the contract");
      }
      continue;
    }
    let mut args = Vec::new();
    let mut caller = None;
    let mut order = Vec::new();
    let mut takes_self = false;
    for arg in &f.sig.inputs {
      match arg {
        FnArg::Receiver(_) => takes_self = true,
        FnArg::Typed(typed) => {
          let Pat::Ident(pat) = &*typed.pat else {
            return err(typed, "a service method's argument must be a plain name");
          };
          order.push(pat.ident.clone());
          if is_named(&typed.ty, "Caller") {
            if caller.is_some() {
              return err(typed, "a service method takes `Caller` once");
            }
            caller = Some(pat.ident.clone());
            continue;
          }
          args.push((pat.ident.clone(), camel(&pat.ident.to_string()), (*typed.ty).clone()));
        }
      }
    }
    if !takes_self {
      return err(&f.sig, "a service method takes `&self`");
    }
    let returns = match &f.sig.output {
      ReturnType::Default => syn::parse_quote!(()),
      ReturnType::Type(_, ty) => (**ty).clone(),
    };
    methods.push(ServiceMethod {
      ident: f.sig.ident.clone(),
      wire: camel(&f.sig.ident.to_string()),
      args,
      caller,
      order,
      returns_result: is_result(&returns),
      returns,
      is_async: f.sig.asyncness.is_some(),
      cache,
      writes,
    });
  }

  let mut arms = Vec::new();
  let mut declared = Vec::new();
  let mut defined = Vec::new();
  for m in &methods {
    let ident = &m.ident;
    let wire = &m.wire;
    let arg_idents: Vec<_> = m.args.iter().map(|(ident, _, _)| format_ident!("arg_{}", ident)).collect();
    let arg_keys: Vec<_> = m.args.iter().map(|(_, key, _)| key.clone()).collect();
    let arg_types: Vec<_> = m.args.iter().map(|(_, _, ty)| ty.clone()).collect();
    let returns = &m.returns;
    let params: Vec<proc_macro2::TokenStream> = m
      .order
      .iter()
      .map(|ident| match m.caller.as_ref() == Some(ident) {
        true => quote! { caller },
        false => {
          let ident = format_ident!("arg_{}", ident);
          quote! { #ident }
        }
      })
      .collect();
    let awaited = match m.is_async {
      true => quote! { this.#ident(#(#params),*).await },
      false => quote! { this.#ident(#(#params),*) },
    };
    let answer = match m.returns_result {
      true => quote! { answered.map(::snapfire_fsr_runtime::IntoNativeValue::into_native_value) },
      false => quote! { Ok(::snapfire_fsr_runtime::IntoNativeValue::into_native_value(answered)) },
    };
    arms.push(quote! {
      #wire => {
        #( let #arg_idents: #arg_types = match ::snapfire_fsr_runtime::native_arg(&args, #arg_keys, #wire) {
            Ok(v) => v,
            Err(e) => {
              let error = ::snapfire_fsr_runtime::ServiceError::new(e.kind, #name, #wire, e.message);
              return ::std::boxed::Box::pin(async move { Err(error) });
            }
          }; )*
        ::std::boxed::Box::pin(async move {
          let answered = #awaited;
          #answer
        })
      }
    });
    let cached = match &m.cache {
      Some(cache) => {
        let ttl = &cache.ttl;
        let tags = &cache.tags;
        let scope = match cache.scope.as_str() {
          "shared" => quote! { ::snapfire_fsr_service::Scope::Shared },
          "subject" => quote! { ::snapfire_fsr_service::Scope::Subject },
          _ => quote! { ::snapfire_fsr_service::Scope::Private },
        };
        let stale = match &cache.stale {
          Some(stale) => quote! { .stale(#stale) },
          None => quote! {},
        };
        quote! {
          let method = method.cached(
            ::snapfire_fsr_service::Freshness::ttl(#ttl)
              .tags(::std::vec::Vec::<::std::string::String>::from([#(::std::string::String::from(#tags)),*]))
              .scope(#scope)
              #stale,
          );
        }
      }
      None => quote! {},
    };
    let writes = match m.writes.is_empty() {
      true => quote! {},
      false => {
        let tags = &m.writes;
        quote! { let method = method.writes([#(#tags),*]); }
      }
    };
    declared.push(quote! {
      .method(#wire, {
        let method = ::snapfire_fsr_service::Method::new(
          ::std::vec![#(::snapfire_fsr_service::Field::new(#arg_keys, <#arg_types as ::snapfire_fsr_service::ContractType>::contract_type())),*],
          <#returns as ::snapfire_fsr_service::ContractType>::contract_type(),
        );
        #cached
        #writes
        method
      })
    });
    defined.push(quote! {
      #( <#arg_types as ::snapfire_fsr_service::ContractType>::define(&mut contract.types); )*
      <#returns as ::snapfire_fsr_service::ContractType>::define(&mut contract.types);
    });
  }

  let clone = quote_spanned! {ty.span()=> <#ty as ::std::clone::Clone>::clone(self) };
  let state = quote_spanned! {ty.span()=> const _: fn() = || { fn needs<T: ::snapfire_fsr_runtime::CallState>() {} needs::<#ty>(); }; };
  let linked = format_ident!("__SF_LINKED_{}", name.to_uppercase());
  let expanded = quote! {
    #block
    #state

    #[::snapfire_fsr_service::__linkme::distributed_slice(::snapfire_fsr_service::LINKED)]
    #[linkme(crate = ::snapfire_fsr_service::__linkme)]
    #[doc(hidden)]
    static #linked: fn() -> ::snapfire_fsr_service::Contract = <#ty as ::snapfire_fsr_service::DeclaredService>::contract;

    impl ::snapfire_fsr_service::Transport for #ty {
      fn call(
        &self,
        call: ::snapfire_fsr_service::Call,
      ) -> ::snapfire_fsr_runtime::BoxFuture<'static, ::std::result::Result<::snapfire_fsr_core::Value, ::snapfire_fsr_runtime::ServiceError>> {
        let this = ::std::sync::Arc::new(#clone);
        let caller = ::snapfire_fsr_service::Caller::of(&call);
        let args = call.args;
        match call.method.as_str() {
          #(#arms)*
          other => {
            let error = ::snapfire_fsr_runtime::ServiceError::new(
              ::snapfire_fsr_runtime::FailureKind::NotFound,
              #name,
              other,
              ::std::format!("no method `{}` on `{}`", other, #name),
            );
            ::std::boxed::Box::pin(async move { Err(error) })
          }
        }
      }
    }

    impl ::snapfire_fsr_service::DeclaredService for #ty {
      const NAME: &'static str = #name;

      fn contract() -> ::snapfire_fsr_service::Contract {
        let mut contract = ::snapfire_fsr_service::Contract::new();
        #(#defined)*
        let service = ::snapfire_fsr_service::Service::new() #(#declared)*;
        contract.service(#name, service)
      }
    }
  };
  expanded.into()
}

/// Takes `#[cache(..)]` and `#[writes(..)]` off a method, since nothing
/// downstream knows them. Returns what they said.
fn take_policy(attrs: &mut Vec<syn::Attribute>) -> syn::Result<(Option<Cache>, Vec<String>)> {
  let mut cache = None;
  let mut writes = Vec::new();
  let mut kept = Vec::new();
  for attr in attrs.drain(..) {
    if attr.path().is_ident("cache") {
      let mut ttl = None;
      let mut tags = Vec::new();
      let mut scope = "private".to_owned();
      let mut stale = None;
      attr.parse_nested_meta(|meta| {
        if meta.path.is_ident("ttl") {
          ttl = Some(meta.value()?.parse::<syn::LitStr>()?.value());
        } else if meta.path.is_ident("stale") {
          stale = Some(meta.value()?.parse::<syn::LitStr>()?.value());
        } else if meta.path.is_ident("scope") {
          let value = meta.value()?.parse::<syn::LitStr>()?;
          match value.value().as_str() {
            "private" | "shared" | "subject" => scope = value.value(),
            other => return Err(meta.error(format!("a scope of `{other}`; it is `private`, `shared` or `subject`"))),
          }
        } else if meta.path.is_ident("tags") {
          let array = meta.value()?.parse::<syn::ExprArray>()?;
          for element in array.elems {
            match element {
              syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => tags.push(s.value()),
              other => return Err(syn::Error::new_spanned(other, "a tag is a string literal")),
            }
          }
        } else {
          return Err(meta.error("`cache` takes `ttl`, `tags`, `scope` and `stale`"));
        }
        Ok(())
      })?;
      let Some(ttl) = ttl else {
        return Err(syn::Error::new_spanned(attr, "a cache without a ttl"));
      };
      cache = Some(Cache { ttl, tags, scope, stale });
    } else if attr.path().is_ident("writes") {
      let tags = attr.parse_args_with(syn::punctuated::Punctuated::<syn::LitStr, syn::Token![,]>::parse_terminated)?;
      writes.extend(tags.iter().map(syn::LitStr::value));
    } else {
      kept.push(attr);
    }
  }
  *attrs = kept;
  Ok((cache, writes))
}

fn is_result(ty: &syn::Type) -> bool {
  is_named(ty, "Result")
}

/// What `#[record(...)]` says of a field: the key `name = "..."` gives it and
/// whether `optional` leaves the key out on `None`.
fn record_attrs(field: &syn::Field) -> syn::Result<(Option<String>, bool)> {
  let mut named = None;
  let mut optional = false;
  for attr in field.attrs.iter().filter(|a| a.path().is_ident("record")) {
    attr.parse_nested_meta(|meta| {
      if meta.path.is_ident("name") {
        named = Some(meta.value()?.parse::<syn::LitStr>()?.value());
        Ok(())
      } else if meta.path.is_ident("optional") {
        optional = true;
        Ok(())
      } else {
        Err(meta.error("a record field takes `name = \"...\"` and `optional`"))
      }
    })?;
  }
  if optional && !is_named(&field.ty, "Option") {
    return Err(syn::Error::new_spanned(&field.ty, "`optional` is for an `Option` field, whose key it leaves out on `None`"));
  }
  Ok((named, optional))
}

fn is_named(ty: &syn::Type, name: &str) -> bool {
  match ty {
    syn::Type::Path(p) => p.path.segments.last().is_some_and(|s| s.ident == name),
    _ => false,
  }
}

/// `IntoNativeValue`, `FromNativeValue` and `ContractType` for a struct with
/// named `pub` fields, keyed the way the build declares them: camelCased, or
/// as `#[record(name = "created_at")]` names a field. An enum is a union, written by `record_enum`.
#[proc_macro_derive(Record, attributes(record))]
pub fn record(item: TokenStream) -> TokenStream {
  let input = parse_macro_input!(item as syn::DeriveInput);
  let ident = &input.ident;
  let name = ident.to_string();
  if !input.generics.params.is_empty() {
    return err(&input.generics, "a record has no type parameters");
  }
  let data = match &input.data {
    syn::Data::Struct(data) => data,
    syn::Data::Enum(data) => return record_enum(ident, data),
    syn::Data::Union(_) => return err(&input, "a record is a struct or an enum"),
  };
  let syn::Fields::Named(fields) = &data.fields else {
    return err(&data.fields, "a record's fields are named");
  };
  let mut idents = Vec::new();
  let mut keys = Vec::new();
  let mut types = Vec::new();
  let mut optionals = Vec::new();
  for field in &fields.named {
    if !matches!(field.vis, syn::Visibility::Public(_)) {
      return err(field, "a record's fields are all `pub`; a private field cannot cross");
    }
    let ident = field.ident.clone().expect("named");
    let (named, optional) = match record_attrs(field) {
      Ok(attrs) => attrs,
      Err(e) => return e.to_compile_error().into(),
    };
    keys.push(named.unwrap_or_else(|| camel(&ident.to_string())));
    optionals.push(optional);
    idents.push(ident);
    types.push(field.ty.clone());
  }

  let expanded = quote! {
    impl ::snapfire_fsr_core::record::IntoNativeValue for #ident {
      fn into_native_value(self) -> ::snapfire_fsr_core::Value {
        let mut map = ::snapfire_fsr_core::ValueMap::default();
        #(
          let value = ::snapfire_fsr_core::record::IntoNativeValue::into_native_value(self.#idents);
          if !(#optionals && ::std::matches!(value, ::snapfire_fsr_core::Value::Null)) {
            map.insert(::std::string::String::from(#keys), value);
          }
        )*
        ::snapfire_fsr_core::Value::Map(map)
      }
    }

    impl ::snapfire_fsr_core::record::FromNativeValue for #ident {
      fn from_native_value(value: ::snapfire_fsr_core::Value) -> ::std::option::Option<Self> {
        let ::snapfire_fsr_core::Value::Map(map) = value else { return ::std::option::Option::None };
        ::std::option::Option::Some(Self {
          #( #idents: ::snapfire_fsr_core::record::FromNativeValue::from_native_value(
            map.get(#keys).cloned().unwrap_or(::snapfire_fsr_core::Value::Null),
          )?, )*
        })
      }
    }

    impl ::snapfire_fsr_core::record::ContractType for #ident {
      fn contract_type() -> ::snapfire_fsr_core::record::Type {
        ::snapfire_fsr_core::record::Type::named(#name)
      }

      fn define(types: &mut ::snapfire_fsr_core::record::Types) {
        let def = ::snapfire_fsr_core::record::TypeDef::record(
          ::std::vec![#(::snapfire_fsr_core::record::Field::new(#keys, <#types as ::snapfire_fsr_core::record::ContractType>::contract_type()).present(!#optionals)),*],
        );
        if !::snapfire_fsr_core::record::define_once(types, #name, def) {
          return;
        }
        #( <#types as ::snapfire_fsr_core::record::ContractType>::define(types); )*
      }
    }
  };
  expanded.into()
}

/// A variant's tag: `#[record(name = "...")]` when written, the variant's
/// name with its first letter lowered otherwise.
fn variant_tag(variant: &syn::Variant) -> syn::Result<String> {
  let mut named = None;
  for attr in variant.attrs.iter().filter(|a| a.path().is_ident("record")) {
    attr.parse_nested_meta(|meta| {
      if meta.path.is_ident("name") {
        named = Some(meta.value()?.parse::<syn::LitStr>()?.value());
        Ok(())
      } else {
        Err(meta.error("a record variant takes `name = \"...\"`"))
      }
    })?;
  }
  Ok(named.unwrap_or_else(|| lower_first(&variant.ident.to_string())))
}

fn lower_first(name: &str) -> String {
  let name = name.strip_prefix("r#").unwrap_or(name);
  let mut chars = name.chars();
  match chars.next() {
    Some(first) => first.to_lowercase().chain(chars).collect(),
    None => String::new(),
  }
}

/// The conversions and the contract for an enum: a union whose arms are its
/// variants. A unit variant has no payload, a one-field tuple variant carries
/// that value and a variant with named fields carries a record named for the
/// enum and the variant, `OrderSorted` for `Order::Sorted { .. }`.
fn record_enum(ident: &syn::Ident, data: &syn::DataEnum) -> TokenStream {
  let name = ident.to_string();
  let mut into_arms = Vec::new();
  let mut from_arms = Vec::new();
  let mut arms = Vec::new();
  let mut payloads = Vec::new();
  let mut defines = Vec::new();
  let mut tags: Vec<String> = Vec::new();
  for variant in &data.variants {
    let tag = match variant_tag(variant) {
      Ok(tag) => tag,
      Err(e) => return e.to_compile_error().into(),
    };
    if tags.contains(&tag) {
      return err(variant, &format!("two variants are tagged `{tag}`"));
    }
    tags.push(tag.clone());
    let v = &variant.ident;
    match &variant.fields {
      syn::Fields::Unit => {
        into_arms.push(quote! { Self::#v => ::snapfire_fsr_core::Value::Variant { tag: ::std::string::String::from(#tag), payload: ::std::option::Option::None } });
        from_arms.push(quote! { (#tag, ::std::option::Option::None) => ::std::option::Option::Some(Self::#v) });
        arms.push(quote! { ::snapfire_fsr_core::record::Variant::unit(#tag) });
      }
      syn::Fields::Unnamed(fields) if fields.unnamed.len() == 1 => {
        let ty = &fields.unnamed[0].ty;
        into_arms.push(quote! {
          Self::#v(value) => ::snapfire_fsr_core::Value::Variant {
            tag: ::std::string::String::from(#tag),
            payload: ::std::option::Option::Some(::std::boxed::Box::new(::snapfire_fsr_core::record::IntoNativeValue::into_native_value(value))),
          }
        });
        from_arms.push(quote! {
          (#tag, ::std::option::Option::Some(payload)) => ::std::option::Option::Some(Self::#v(::snapfire_fsr_core::record::FromNativeValue::from_native_value(*payload)?))
        });
        arms.push(quote! { ::snapfire_fsr_core::record::Variant::with(#tag, <#ty as ::snapfire_fsr_core::record::ContractType>::contract_type()) });
        defines.push(quote! { <#ty as ::snapfire_fsr_core::record::ContractType>::define(types); });
      }
      syn::Fields::Unnamed(_) => return err(&variant.fields, "a record variant carries one value or named fields"),
      syn::Fields::Named(fields) => {
        let payload = format!("{name}{v}");
        let mut idents = Vec::new();
        let mut keys = Vec::new();
        let mut types = Vec::new();
        let mut optionals = Vec::new();
        for field in &fields.named {
          let (named, optional) = match record_attrs(field) {
            Ok(attrs) => attrs,
            Err(e) => return e.to_compile_error().into(),
          };
          let field_ident = field.ident.clone().expect("named");
          keys.push(named.unwrap_or_else(|| camel(&field_ident.to_string())));
          optionals.push(optional);
          idents.push(field_ident);
          types.push(field.ty.clone());
        }
        into_arms.push(quote! {
          Self::#v { #(#idents),* } => {
            let mut map = ::snapfire_fsr_core::ValueMap::default();
            #(
              let value = ::snapfire_fsr_core::record::IntoNativeValue::into_native_value(#idents);
              if !(#optionals && ::std::matches!(value, ::snapfire_fsr_core::Value::Null)) {
                map.insert(::std::string::String::from(#keys), value);
              }
            )*
            ::snapfire_fsr_core::Value::Variant {
              tag: ::std::string::String::from(#tag),
              payload: ::std::option::Option::Some(::std::boxed::Box::new(::snapfire_fsr_core::Value::Map(map))),
            }
          }
        });
        from_arms.push(quote! {
          (#tag, ::std::option::Option::Some(payload)) => {
            let ::snapfire_fsr_core::Value::Map(map) = *payload else { return ::std::option::Option::None };
            ::std::option::Option::Some(Self::#v {
              #( #idents: ::snapfire_fsr_core::record::FromNativeValue::from_native_value(
                map.get(#keys).cloned().unwrap_or(::snapfire_fsr_core::Value::Null),
              )?, )*
            })
          }
        });
        arms.push(quote! { ::snapfire_fsr_core::record::Variant::with(#tag, ::snapfire_fsr_core::record::Type::named(#payload)) });
        payloads.push(quote! {
          ::snapfire_fsr_core::record::define_once(
            types,
            #payload,
            ::snapfire_fsr_core::record::TypeDef::record(
              ::std::vec![#(::snapfire_fsr_core::record::Field::new(#keys, <#types as ::snapfire_fsr_core::record::ContractType>::contract_type()).present(!#optionals)),*],
            ),
          );
        });
        defines.push(quote! { #( <#types as ::snapfire_fsr_core::record::ContractType>::define(types); )* });
      }
    }
  }

  let expanded = quote! {
    impl ::snapfire_fsr_core::record::IntoNativeValue for #ident {
      fn into_native_value(self) -> ::snapfire_fsr_core::Value {
        match self {
          #(#into_arms,)*
        }
      }
    }

    impl ::snapfire_fsr_core::record::FromNativeValue for #ident {
      fn from_native_value(value: ::snapfire_fsr_core::Value) -> ::std::option::Option<Self> {
        let ::snapfire_fsr_core::Value::Variant { tag, payload } = value else { return ::std::option::Option::None };
        match (tag.as_str(), payload) {
          #(#from_arms,)*
          _ => ::std::option::Option::None,
        }
      }
    }

    impl ::snapfire_fsr_core::record::ContractType for #ident {
      fn contract_type() -> ::snapfire_fsr_core::record::Type {
        ::snapfire_fsr_core::record::Type::named(#name)
      }

      fn define(types: &mut ::snapfire_fsr_core::record::Types) {
        if !::snapfire_fsr_core::record::define_once(types, #name, ::snapfire_fsr_core::record::TypeDef::Union { variants: ::std::vec![#(#arms),*] }) {
          return;
        }
        #(#payloads)*
        #(#defines)*
      }
    }
  };
  expanded.into()
}

fn err(spanned: &impl syn::spanned::Spanned, message: &str) -> TokenStream {
  syn::Error::new(spanned.span(), message).to_compile_error().into()
}

/// `list_rooms` reads as `listRooms`, the way the contract already renames a
/// method for TypeScript.
fn camel(name: &str) -> String {
  let name = name.strip_prefix("r#").unwrap_or(name);
  let mut out = String::with_capacity(name.len());
  let mut upper = false;
  for c in name.chars() {
    match c {
      '_' => upper = true,
      c if upper => {
        out.extend(c.to_uppercase());
        upper = false;
      }
      c => out.push(c),
    }
  }
  out
}

/// `Fleet` declares as `fleet`, the name a body calls the service or the native module by when it names none.
fn snake(name: &str) -> String {
  let mut out = String::with_capacity(name.len() + 4);
  for (i, c) in name.chars().enumerate() {
    if c.is_ascii_uppercase() {
      if i > 0 {
        out.push('_');
      }
      out.extend(c.to_lowercase());
    } else {
      out.push(c);
    }
  }
  out
}

/// How a field or variant is named in the serialized form: `#[serde(rename = "...")]`, else the container's
/// `rename_all` applied, else the Rust name. `None` for a field serde leaves out.
struct SerdeName {
  name: Option<String>,
  skip: bool,
}

fn serde_rename_all(attrs: &[syn::Attribute]) -> syn::Result<Option<String>> {
  let mut rule = None;
  for attr in attrs.iter().filter(|a| a.path().is_ident("serde")) {
    attr.parse_nested_meta(|meta| {
      if meta.path.is_ident("rename_all") {
        rule = Some(meta.value()?.parse::<syn::LitStr>()?.value());
      } else if meta.input.peek(syn::Token![=]) {
        meta.value()?.parse::<syn::Expr>()?;
      } else if meta.input.peek(syn::token::Paren) {
        meta.parse_nested_meta(|inner| {
          if inner.input.peek(syn::Token![=]) {
            inner.value()?.parse::<syn::Expr>()?;
          }
          Ok(())
        })?;
      }
      Ok(())
    })?;
  }
  Ok(rule)
}

fn serde_name(attrs: &[syn::Attribute]) -> syn::Result<SerdeName> {
  let mut out = SerdeName { name: None, skip: false };
  for attr in attrs.iter().filter(|a| a.path().is_ident("serde")) {
    attr.parse_nested_meta(|meta| {
      if meta.path.is_ident("rename") {
        if meta.input.peek(syn::Token![=]) {
          out.name = Some(meta.value()?.parse::<syn::LitStr>()?.value());
        } else {
          meta.parse_nested_meta(|inner| {
            let value = inner.value()?.parse::<syn::LitStr>()?.value();
            if inner.path.is_ident("serialize") {
              out.name = Some(value);
            }
            Ok(())
          })?;
        }
      } else if meta.path.is_ident("skip") || meta.path.is_ident("skip_serializing") {
        out.skip = true;
      } else if meta.path.is_ident("flatten") {
        return Err(meta.error("`Options` lists a struct's own keys; a flattened field is not supported"));
      } else if meta.input.peek(syn::Token![=]) {
        meta.value()?.parse::<syn::Expr>()?;
      } else if meta.input.peek(syn::token::Paren) {
        meta.parse_nested_meta(|inner| {
          if inner.input.peek(syn::Token![=]) {
            inner.value()?.parse::<syn::Expr>()?;
          }
          Ok(())
        })?;
      }
      Ok(())
    })?;
  }
  Ok(out)
}

/// `words` joined as serde's `rename_all` rule writes them.
fn cased(words: &[String], rule: &str) -> Option<String> {
  let capital = |w: &String| {
    let mut chars = w.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect::<String>()).unwrap_or_default()
  };
  Some(match rule {
    "lowercase" => words.concat(),
    "UPPERCASE" => words.concat().to_uppercase(),
    "PascalCase" => words.iter().map(capital).collect(),
    "camelCase" => words.iter().enumerate().map(|(i, w)| if i == 0 { w.clone() } else { capital(w) }).collect(),
    "snake_case" => words.join("_"),
    "SCREAMING_SNAKE_CASE" => words.join("_").to_uppercase(),
    "kebab-case" => words.join("-"),
    "SCREAMING-KEBAB-CASE" => words.join("-").to_uppercase(),
    _ => return None,
  })
}

/// A snake_case field name's words, lowercased.
fn field_words(name: &str) -> Vec<String> {
  name.strip_prefix("r#").unwrap_or(name).split('_').filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// A PascalCase variant name's words, lowercased.
fn variant_words(name: &str) -> Vec<String> {
  let mut words: Vec<String> = Vec::new();
  for c in name.strip_prefix("r#").unwrap_or(name).chars() {
    if c.is_uppercase() || words.is_empty() {
      words.push(String::new());
    }
    words.last_mut().expect("a word").extend(c.to_lowercase());
  }
  words
}

/// The serialized name of a field (`variant` false) or a variant under `rule`. serde keeps a field's underscores for
/// `lowercase` and `UPPERCASE` and runs a variant's words together, and so does this.
fn serialized_name(name: &str, rule: Option<&str>, variant: bool) -> syn::Result<String> {
  let bare = name.strip_prefix("r#").unwrap_or(name);
  let Some(rule) = rule else { return Ok(bare.to_owned()) };
  let words = if variant { variant_words(bare) } else { field_words(bare) };
  let named = match (variant, rule) {
    (false, "lowercase") => Some(bare.to_lowercase()),
    (false, "UPPERCASE") => Some(bare.to_uppercase()),
    _ => cased(&words, rule),
  };
  named.ok_or_else(|| syn::Error::new(proc_macro2::Span::call_site(), format!("`rename_all = \"{rule}\"` is not a serde rule")))
}

/// A field's `///` lines joined with spaces.
fn doc_text(attrs: &[syn::Attribute]) -> String {
  let lines: Vec<String> = attrs
    .iter()
    .filter(|a| a.path().is_ident("doc"))
    .filter_map(|a| match &a.meta {
      syn::Meta::NameValue(nv) => match &nv.value {
        syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => Some(s.value().trim().to_owned()),
        _ => None,
      },
      _ => None,
    })
    .filter(|line| !line.is_empty())
    .collect();
  lines.join(" ")
}

#[derive(Default)]
struct OptionAttrs {
  min: Option<f64>,
  max: Option<f64>,
  choices: Option<String>,
  values: Option<syn::Path>,
  skip: bool,
}

fn number_of(meta: &syn::meta::ParseNestedMeta) -> syn::Result<f64> {
  let expr: syn::Expr = meta.value()?.parse()?;
  let (negative, lit) = match &expr {
    syn::Expr::Unary(syn::ExprUnary { op: syn::UnOp::Neg(_), expr, .. }) => (true, expr.as_ref()),
    other => (false, other),
  };
  let value = match lit {
    syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Int(i), .. }) => i.base10_parse::<f64>()?,
    syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Float(f), .. }) => f.base10_parse::<f64>()?,
    other => return Err(syn::Error::new_spanned(other, "a number")),
  };
  Ok(if negative { -value } else { value })
}

fn option_attrs(attrs: &[syn::Attribute]) -> syn::Result<OptionAttrs> {
  let mut out = OptionAttrs::default();
  for attr in attrs.iter().filter(|a| a.path().is_ident("option")) {
    attr.parse_nested_meta(|meta| {
      if meta.path.is_ident("min") {
        out.min = Some(number_of(&meta)?);
      } else if meta.path.is_ident("max") {
        out.max = Some(number_of(&meta)?);
      } else if meta.path.is_ident("choices") {
        out.choices = Some(meta.value()?.parse::<syn::LitStr>()?.value());
      } else if meta.path.is_ident("values") {
        out.values = Some(meta.value()?.parse::<syn::Path>()?);
      } else if meta.path.is_ident("skip") {
        out.skip = true;
      } else {
        return Err(meta.error("`option` takes `min = n`, `max = n`, `choices = \"a, b\"`, `values = function` or `skip`"));
      }
      Ok(())
    })?;
  }
  Ok(out)
}

/// `Options` for a settings struct: each field serde writes, under the name serde writes it, with the kind its type
/// lists as, its value in `Default::default()` and its `///` text. `#[option(min = n, max = n)]` gives a range,
/// `#[option(choices = "a, b")]` the values a string takes, `#[option(values = function)]` takes them from a function
/// answering anything that displays and `#[option(skip)]` leaves a field out. On a unit enum it
/// is `OptionKind`: a string taking each variant's serde name.
#[proc_macro_derive(Options, attributes(option))]
pub fn options(item: TokenStream) -> TokenStream {
  let input = parse_macro_input!(item as syn::DeriveInput);
  match options_impl(&input) {
    Ok(tokens) => tokens.into(),
    Err(e) => e.to_compile_error().into(),
  }
}

fn options_impl(input: &syn::DeriveInput) -> syn::Result<proc_macro2::TokenStream> {
  let ident = &input.ident;
  let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
  let rule = serde_rename_all(&input.attrs)?;
  match &input.data {
    syn::Data::Enum(data) => {
      let mut names = Vec::new();
      for variant in &data.variants {
        if !matches!(variant.fields, syn::Fields::Unit) {
          return Err(syn::Error::new_spanned(variant, "`Options` on an enum lists unit variants as a string's values"));
        }
        let serde = serde_name(&variant.attrs)?;
        if serde.skip {
          continue;
        }
        names.push(match serde.name {
          Some(name) => name,
          None => serialized_name(&variant.ident.to_string(), rule.as_deref(), true)?,
        });
      }
      Ok(quote! {
        impl #impl_generics ::snapfire_fsr_core::options::OptionKind for #ident #ty_generics #where_clause {
          fn kind() -> &'static str {
            "string"
          }

          fn values() -> ::std::vec::Vec<::std::string::String> {
            ::std::vec![#(::std::string::String::from(#names)),*]
          }
        }
      })
    }
    syn::Data::Struct(syn::DataStruct { fields: syn::Fields::Named(fields), .. }) => {
      let mut entries = Vec::new();
      for field in &fields.named {
        let serde = serde_name(&field.attrs)?;
        let attrs = option_attrs(&field.attrs)?;
        if serde.skip || attrs.skip {
          continue;
        }
        let rust = field.ident.as_ref().expect("named").to_string();
        let key = match serde.name {
          Some(name) => name,
          None => serialized_name(&rust, rule.as_deref(), false)?,
        };
        let ty = &field.ty;
        let description = doc_text(&field.attrs);
        let min = match attrs.min {
          Some(n) => quote! { ::std::option::Option::Some(#n) },
          None => quote! { ::std::option::Option::None },
        };
        let max = match attrs.max {
          Some(n) => quote! { ::std::option::Option::Some(#n) },
          None => quote! { ::std::option::Option::None },
        };
        let values = match (attrs.choices, attrs.values) {
          (Some(_), Some(path)) => return Err(syn::Error::new_spanned(path, "give `choices` or `values`, not both")),
          (Some(list), None) => quote! { ::snapfire_fsr_core::options::choices(#list) },
          (None, Some(path)) => quote! { ::std::iter::IntoIterator::into_iter(#path()).map(|v| ::std::string::ToString::to_string(&v)).collect() },
          (None, None) => quote! { <#ty as ::snapfire_fsr_core::options::OptionKind>::values() },
        };
        entries.push(quote! {
          ::snapfire_fsr_core::options::OptionInfo {
            key: ::std::string::String::from(#key),
            kind: ::std::string::String::from(<#ty as ::snapfire_fsr_core::options::OptionKind>::kind()),
            default: ::snapfire_fsr_core::options::default_text(defaults.get(#key)),
            min: #min,
            max: #max,
            values: #values,
            description: ::std::string::String::from(#description),
          }
        });
      }
      Ok(quote! {
        impl #impl_generics ::snapfire_fsr_core::options::Options for #ident #ty_generics #where_clause {
          fn options() -> ::std::vec::Vec<::snapfire_fsr_core::options::OptionInfo> {
            let defaults = ::snapfire_fsr_core::options::serialized(&<Self as ::std::default::Default>::default());
            ::std::vec![#(#entries),*]
          }
        }
      })
    }
    _ => Err(syn::Error::new_spanned(input, "`Options` is for a struct with named fields or a unit enum")),
  }
}
