//! The request context a body reads and the kinds of body that read it: each field's name, how it is read and its TypeScript type, and for each kind its file, its export, the one value it is given beside the context and what it may do.

use crate::ext::Ty;

/// How a body may read a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
  /// As a value: `locale`.
  Whole,
  /// One key at a time: `session.cart`.
  Key,
  /// Either way: `params` and `params.id`.
  KeyOrWhole,
  /// As a value or by a path under it: `identity` and `identity.subject`.
  WholeOrPath,
  /// Only by calling a method on it: `services.shop.list()`.
  Calls,
}

impl Access {
  /// Whether the field is a value on its own.
  pub fn whole(self) -> bool {
    matches!(self, Access::Whole | Access::KeyOrWhole | Access::WholeOrPath)
  }

  /// Whether the field is read one key at a time.
  pub fn keyed(self) -> bool {
    matches!(self, Access::Key | Access::KeyOrWhole)
  }
}

/// What reading a field ties a body's answer to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ties {
  /// Nothing: the field is the same on every request.
  Nothing,
  /// The route the request matched, which a prerendered page has one of.
  Route,
  /// The visitor, so one answer serves every request that carries no identity.
  Visitor,
  /// The request.
  Request,
  /// Whatever the method the body calls on it reads.
  Call,
}

macro_rules! context_fields {
  ($($variant:ident = $name:literal, $access:ident, ties $ties:ident, set $set:literal, $ty:expr, $doc:literal;)*) => {
    /// A field of the request context.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum ContextField {
      $($variant,)*
    }

    impl ContextField {
      /// Every field, in the order the `Ctx` interface declares them.
      pub const ALL: &'static [ContextField] = &[$(ContextField::$variant,)*];

      /// The name a body reads the field by.
      pub fn name(self) -> &'static str {
        match self {
          $(ContextField::$variant => $name,)*
        }
      }

      /// The field `name` names.
      pub fn from_name(name: &str) -> Option<ContextField> {
        match name {
          $($name => Some(ContextField::$variant),)*
          _ => None,
        }
      }

      pub fn access(self) -> Access {
        match self {
          $(ContextField::$variant => Access::$access,)*
        }
      }

      pub fn ties(self) -> Ties {
        match self {
          $(ContextField::$variant => Ties::$ties,)*
        }
      }

      /// Whether a test's `ctx({ ... })` may set the field.
      pub fn mocked(self) -> bool {
        match self {
          $(ContextField::$variant => $set,)*
        }
      }

      /// The field's type as the `Ctx` interface declares it.
      pub fn ty(self) -> Ty {
        match self {
          $(ContextField::$variant => $ty,)*
        }
      }

      /// The comment the `Ctx` interface carries above the field, empty for a field that has none.
      pub fn doc(self) -> &'static str {
        match self {
          $(ContextField::$variant => $doc,)*
        }
      }
    }
  };
}

const STRING: Ty = Ty::String;

context_fields! {
  Params = "params", KeyOrWhole, ties Route, set true, Ty::Named("Routes[P]"), "";
  Query = "query", KeyOrWhole, ties Request, set true, Ty::Record(&STRING), "";
  Path = "path", Whole, ties Route, set true, Ty::String, "The path this request matched, query excluded, locale prefix included. Under an action it is the path of the page that called it, which the browser names and nothing checks. It is empty when no page called it.";
  Session = "session", Key, ties Request, set true, Ty::Named("Session"), "";
  Identity = "identity", WholeOrPath, ties Visitor, set true, Ty::Union(&[Ty::Named("Identity"), Ty::Null]), "";
  Locale = "locale", Whole, ties Nothing, set true, Ty::String, "The request's locale as the configuration spells it, `fr_FR` or `fr`; `en` without a `[locales]` section.";
  Locales = "locales", Whole, ties Nothing, set true, Ty::Array(&STRING), "The locales the application serves, in the order `[locales]` declares them. The same on every request, so a body reading it still prerenders.";
  Host = "host", Whole, ties Request, set true, Ty::Union(&[Ty::String, Ty::Null]), "The host the request named, when `[server] hosts` lists it; null when it does not, null whenever that key is unset.";
  Origin = "origin", Whole, ties Nothing, set true, Ty::Union(&[Ty::String, Ty::Null]), "`document.origin` for this deployment, the scheme and host it is reached over; null when the configuration names none. The same on every request, so a body reading it still prerenders.";
  Address = "address", Whole, ties Request, set false, Ty::Union(&[Ty::Named("Address"), Ty::Null]), "The navigation's own request when this render is an intercept, null otherwise. A layout the document keeps loads under the document's request, so `params`, `query` and `path` are the document's there and this is the navigation's.";
  Config = "config", Key, ties Nothing, set true, Ty::Named("Config"), "`[public]` from the configuration, one field per key, typed from the value written there.";
  Services = "services", Calls, ties Call, set true, Ty::Named("Services"), "";
  Native = "native", Calls, ties Route, set false, Ty::Named("Natives"), "The application's own Rust, in this process. A method the build read as `fn` answers a value; an `async fn` answers a promise.";
  Now = "now", Whole, ties Request, set false, Ty::BigInt, "Milliseconds since the Unix epoch.";
  Headers = "headers", Calls, ties Request, set true, Ty::Named("RequestHeaders"), "The headers the request came with. A name is matched without regard to case.";
  Cookies = "cookies", Calls, ties Request, set true, Ty::Named("Cookies"), "The cookies the request came with, by name, with the ones this request has set since. An action, a route handler and a middleware set and delete one.";
  Response = "response", Calls, ties Request, set false, Ty::Named("ResponseHead"), "The headers this body adds to the response the request is answered with.";
}

/// The members of the `Ctx` interface, one line per field under its comment.
pub fn ctx_members() -> String {
  let mut out = String::new();
  for field in ContextField::ALL {
    if !field.doc().is_empty() {
      out.push_str(&format!("  /** {} */\n", field.doc()));
    }
    out.push_str(&format!("  {}: {};\n", field.name(), field.ty().typescript()));
  }
  out
}

/// The keys `cookies.set` reads beside `name` and `value`.
pub const COOKIE_OPTIONS: [&str; 8] = ["path", "domain", "expires", "maxAge", "sameSite", "httpOnly", "secure", "partitioned"];

/// The types the context's `headers`, `cookies` and `response` name, as the host module declares them.
pub const EXCHANGE_TYPES: &str = r#"/** A request's headers, read as the web's `Headers` reads them. */
export interface RequestHeaders {
  /** The header's value, several joined by `, `; null when the request has none. */
  get(name: string): string | null;
  has(name: string): boolean;
}

/** A cookie as the web's Cookie Store names its parts. */
export interface Cookie {
  name: string;
  value: string;
}

/** What `cookies.set` takes beside the name and the value. */
export interface CookieInit {
  name: string;
  value: string;
  /** `/` when absent. */
  path?: string;
  domain?: string;
  /** When the cookie ends, in milliseconds since the Unix epoch. */
  expires?: number | bigint | null;
  /** How many seconds the cookie lasts. A cookie with neither this nor `expires` ends with the browser's session. */
  maxAge?: number;
  /** `lax` when absent. */
  sameSite?: "strict" | "lax" | "none";
  /** Whether scripts in the page are kept from reading it. True when absent. */
  httpOnly?: boolean;
  /** Whether it is sent over HTTPS alone. As the session's cookie is when absent. */
  secure?: boolean;
  partitioned?: boolean;
}

/** The request's cookies, in the shape of the web's Cookie Store. */
export interface Cookies {
  get(name: string): Cookie | null;
  getAll(): Cookie[];
  set(name: string, value: string): void;
  set(cookie: CookieInit): void;
  delete(name: string): void;
  delete(cookie: { name: string; path?: string; domain?: string }): void;
}

/** The headers a body adds to the response, written as a `Response`'s are. */
export interface ResponseHead {
  headers: {
    set(name: string, value: string): void;
    append(name: string, value: string): void;
    delete(name: string): void;
  };
}

"#;

/// The locale of a request when the application configures none, and of a context nothing resolved one for.
pub const DEFAULT_LOCALE: &str = "en";

/// The schemes a theme answers, each written as `<html data-sf-scheme>`. A build writes a theme's colours for these and for a document with no scheme.
pub const SCHEMES: &[&str] = &["light", "dark"];

/// The `Scheme` type of the host module: one of [`SCHEMES`].
pub fn scheme_type() -> String {
  SCHEMES.iter().map(|scheme| format!("\"{scheme}\"")).collect::<Vec<_>>().join(" | ")
}

/// Whether a test's `ctx({ request: { ... } })` writes a field of the request line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
  /// The test names it.
  Always,
  /// The test may leave it out and reads what a request with no query, no site and no header has.
  Maybe,
  /// The host works it out from the rest.
  Never,
}

macro_rules! request_fields {
  ($($variant:ident = $name:literal, written $written:ident, $ty:expr, $doc:literal;)*) => {
    /// A field of the request line a middleware reads as `request`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum RequestField {
      $($variant,)*
    }

    impl RequestField {
      /// Every field, in the order the `RequestLine` interface declares them.
      pub const ALL: &'static [RequestField] = &[$(RequestField::$variant,)*];

      pub fn name(self) -> &'static str {
        match self {
          $(RequestField::$variant => $name,)*
        }
      }

      /// The field `name` names.
      pub fn from_name(name: &str) -> Option<RequestField> {
        match name {
          $($name => Some(RequestField::$variant),)*
          _ => None,
        }
      }

      pub fn written(self) -> Written {
        match self {
          $(RequestField::$variant => Written::$written,)*
        }
      }

      /// The field's type as the `RequestLine` interface declares it.
      pub fn ty(self) -> Ty {
        match self {
          $(RequestField::$variant => $ty,)*
        }
      }

      /// The comment the `RequestLine` interface carries above the field, empty for a field that has none.
      pub fn doc(self) -> &'static str {
        match self {
          $(RequestField::$variant => $doc,)*
        }
      }
    }
  };
}

request_fields! {
  Method = "method", written Always, Ty::String, "";
  Path = "path", written Always, Ty::String, "";
  Search = "search", written Maybe, Ty::String, "The query as the request sent it, percent-encoding untouched, with its leading `?`; empty when it has none. `path + search` is the address the request asked for.";
  Payload = "payload", written Never, Ty::Boolean, "Whether the request is a navigation's payload rather than a document.";
  Site = "site", written Maybe, Ty::Union(&[Ty::String, Ty::Null]), "The mounted site the path belongs to; null on a route of the application's own.";
  Headers = "headers", written Maybe, Ty::Record(&STRING), "The headers the request came with, by lowercase name. A header sent more than once is its values joined by `, `.";
}

/// The members of the `RequestLine` interface, one line per field under its comment.
pub fn request_line_members() -> String {
  let mut out = String::new();
  for field in RequestField::ALL {
    if !field.doc().is_empty() {
      out.push_str(&format!("  /** {} */\n", field.doc()));
    }
    out.push_str(&format!("  {}: {};\n", field.name(), field.ty().typescript()));
  }
  out
}

/// The type of the `request` a test's `ctx({ ... })` writes: each field a test names, the ones it may leave out optional.
pub fn mock_request_type() -> String {
  let fields: Vec<String> = RequestField::ALL
    .iter()
    .filter_map(|field| match field.written() {
      Written::Always => Some(format!("{}: {}", field.name(), field.ty().typescript())),
      Written::Maybe => Some(format!("{}?: {}", field.name(), field.ty().typescript())),
      Written::Never => None,
    })
    .collect();
  format!("{{ {} }}", fields.join("; "))
}

/// The fields of the request line as a sentence lists them.
pub fn request_fields() -> String {
  listed(&RequestField::ALL.iter().map(|field| field.name()).collect::<Vec<_>>(), "and")
}

/// The fields of the request line a test's `ctx({ request: { ... } })` writes as a sentence lists them.
pub fn mock_request_fields() -> String {
  listed(&RequestField::ALL.iter().filter(|field| field.written() != Written::Never).map(|field| field.name()).collect::<Vec<_>>(), "and")
}

/// The value a kind of body is given beside the context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extra {
  /// The name the body reads it by.
  pub name: &'static str,
  pub ty: Ty,
  /// The type parameter of the kind's context type that `ty` names, as the type declares it: `Input = void`.
  pub param: Option<&'static str>,
  /// Whether a test's `ctx({ ... })` holds the value under `name`. A value that is not held is written in the call.
  pub mocked: bool,
}

/// The exports of a file that are bodies of one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exports {
  /// The first of these names the file exports.
  Named(&'static [&'static str]),
  /// Every export.
  Any,
}

impl Exports {
  /// Whether an export called `name` is a body of the kind.
  pub fn names(self, name: &str) -> bool {
    match self {
      Exports::Named(names) => names.contains(&name),
      Exports::Any => true,
    }
  }
}

/// The methods a `route` file exports a handler for.
pub const HANDLER_METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];

macro_rules! body_kinds {
  ($($variant:ident = $label:literal, ctx $ctx:literal, route $route:literal, test $test:literal, files $files:expr, exports $exports:expr, extra $extra:expr, value $value:literal, extend $extend:literal, redirect $redirect:literal, next $next:literal, without $without:expr;)*) => {
    /// A kind of body.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum BodyKind {
      $($variant,)*
    }

    impl BodyKind {
      pub const ALL: &'static [BodyKind] = &[$(BodyKind::$variant,)*];

      /// The values a test's `ctx({ ... })` holds for the kinds a test runs, each once.
      pub fn mocked() -> Vec<Extra> {
        let mut held: Vec<Extra> = Vec::new();
        for extra in BodyKind::ALL.iter().filter(|kind| kind.tested()).filter_map(|kind| kind.extra()).filter(|extra| extra.mocked) {
          if !held.iter().any(|known| known.name == extra.name) {
            held.push(extra);
          }
        }
        held
      }

      /// The kind as a message names it, with its article: `an action`.
      pub fn label(self) -> &'static str {
        match self {
          $(BodyKind::$variant => $label,)*
        }
      }

      /// The name of the kind's context type. `Ctx` for a kind given the context and nothing else.
      pub fn ctx(self) -> &'static str {
        match self {
          $(BodyKind::$variant => $ctx,)*
        }
      }

      /// Whether a body of the kind belongs to one route, so its context type takes the route.
      pub fn route(self) -> bool {
        match self {
          $(BodyKind::$variant => $route,)*
        }
      }

      /// Whether a body test may import and run the kind.
      pub fn tested(self) -> bool {
        match self {
          $(BodyKind::$variant => $test,)*
        }
      }

      /// The files that hold the kind, each without its extension.
      pub fn files(self) -> &'static [&'static str] {
        match self {
          $(BodyKind::$variant => $files,)*
        }
      }

      pub fn exports(self) -> Exports {
        match self {
          $(BodyKind::$variant => $exports,)*
        }
      }

      pub fn extra(self) -> Option<Extra> {
        match self {
          $(BodyKind::$variant => $extra,)*
        }
      }

      /// Whether the export may be a plain value in place of a function.
      pub fn value(self) -> bool {
        match self {
          $(BodyKind::$variant => $value,)*
        }
      }

      /// Whether the body may call `session.extend`.
      pub fn extends(self) -> bool {
        match self {
          $(BodyKind::$variant => $extend,)*
        }
      }

      /// Whether the body may call `redirect` and `notice`.
      pub fn redirects(self) -> bool {
        match self {
          $(BodyKind::$variant => $redirect,)*
        }
      }

      /// Whether the body is given `next`.
      pub fn next(self) -> bool {
        match self {
          $(BodyKind::$variant => $next,)*
        }
      }

      /// The context fields the host has nothing to fill for the kind.
      pub fn without(self) -> &'static [ContextField] {
        match self {
          $(BodyKind::$variant => $without,)*
        }
      }

      /// Whether the kind's context has `field`.
      pub fn has(self, field: ContextField) -> bool {
        !self.without().contains(&field)
      }

      /// Whether the body may set and delete a cookie: the kinds that answer a write or stand in front of every request.
      pub fn sets_cookies(self) -> bool {
        self.extends()
      }
    }
  };
}

const LOADER_FILES: &[&str] = &["page.loader", "layout.loader"];

/// The names of the files a build reads in a route's directory and at the top of an application, each written once.
pub mod route_files {
  /// A page's component file, without its extension.
  pub const PAGE: &str = "page";
  /// A layout's component file, without its extension.
  pub const LAYOUT: &str = "layout";
  /// The component shown for a path no route matches, without its extension.
  pub const NOT_FOUND: &str = "not-found";
  /// The component shown while a route or a slot loads, without its extension.
  pub const LOADING: &str = "loading";
  /// What a loader's file name ends with, after the name of the file it loads for.
  pub const LOADER_ENDING: &str = ".loader.ts";
  pub const PAGE_LOADER: &str = "page.loader.ts";
  pub const LAYOUT_LOADER: &str = "layout.loader.ts";
  pub const ACTIONS: &str = "actions.ts";
  pub const HANDLER: &str = "route.ts";
  pub const MIDDLEWARE: &str = "middleware.ts";
  pub const THEME: &str = "theme.ts";
}
impl BodyKind {
  /// Whether the kind's one file sits at the top of the application, where a build reads it by name, and not under the routes.
  pub fn at_root(self) -> bool {
    match self {
      BodyKind::Middleware | BodyKind::Theme => true,
      BodyKind::Loader | BodyKind::Meta | BodyKind::Store | BodyKind::Defaults | BodyKind::Paths | BodyKind::Action | BodyKind::Handler | BodyKind::Images => false,
    }
  }

  /// Whether `name`, a file's name with its extension, is one a kind lists in `files` as a `.ts` file: `page.loader.ts`, `actions.ts`, `route.ts`, `middleware.ts` or `theme.ts`.
  pub fn names_file(name: &str) -> bool {
    name.strip_suffix(".ts").is_some_and(|stem| BodyKind::ALL.iter().any(|kind| kind.files().contains(&stem)))
  }

  /// The files a build reads at the top of an application, each by its name: `middleware.ts` and `theme.ts`.
  pub fn root_files() -> Vec<String> {
    BodyKind::ALL.iter().filter(|kind| kind.at_root()).flat_map(|kind| kind.files().iter().map(|file| format!("{file}.ts"))).collect()
  }
}

const DATA: Option<Extra> = Some(Extra { name: "data", ty: Ty::Named("Data"), param: Some("Data"), mocked: false });
const INPUT: Option<Extra> = Some(Extra { name: "input", ty: Ty::Named("Input"), param: Some("Input = void"), mocked: true });

body_kinds! {
  Loader = "a loader", ctx "Ctx", route true, test true, files LOADER_FILES, exports Exports::Named(&["load"]), extra None, value false, extend false, redirect false, next false, without &[];
  Meta = "a meta", ctx "MetaCtx", route true, test true, files LOADER_FILES, exports Exports::Named(&["meta"]), extra DATA, value true, extend false, redirect false, next false, without &[];
  Store = "a store", ctx "StoreCtx", route true, test true, files LOADER_FILES, exports Exports::Named(&["store"]), extra DATA, value false, extend false, redirect false, next false, without &[];
  Defaults = "a defaults", ctx "DefaultsCtx", route true, test true, files LOADER_FILES, exports Exports::Named(&["defaults"]), extra DATA, value false, extend false, redirect false, next false, without &[];
  Paths = "a paths", ctx "Ctx", route true, test true, files &["page.loader"], exports Exports::Named(&["paths"]), extra None, value false, extend false, redirect false, next false, without &[];
  Action = "an action", ctx "ActionCtx", route false, test true, files &["actions"], exports Exports::Any, extra INPUT, value false, extend true, redirect true, next false, without &[ContextField::Params, ContextField::Query];
  Handler = "a route handler", ctx "HandlerCtx", route true, test true, files &["route"], exports Exports::Named(&HANDLER_METHODS), extra INPUT, value false, extend true, redirect true, next false, without &[];
  Middleware = "a middleware", ctx "MiddlewareCtx", route false, test true, files &["middleware"], exports Exports::Named(&["middleware"]), extra Some(Extra { name: "request", ty: Ty::Named("RequestLine"), param: None, mocked: true }), value false, extend true, redirect false, next true, without &[ContextField::Params, ContextField::Response];
  Theme = "a theme", ctx "ThemeCtx", route false, test false, files &["theme"], exports Exports::Named(&["theme"]), extra Some(Extra { name: "theme", ty: Ty::Named("RouteTheme"), param: None, mocked: false }), value false, extend false, redirect false, next false, without &[];
  Images = "a card image list", ctx "Ctx", route true, test false, files &["opengraph-image", "twitter-image"], exports Exports::Named(&["images", "generateImageMetadata"]), extra None, value false, extend false, redirect false, next false, without &[];
}

/// `names` as a sentence lists them, each in backticks with `last` before the final one: `` `a`, `b` and `c` ``.
pub fn listed(names: &[&str], last: &str) -> String {
  let ticked: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
  match ticked.split_last() {
    Some((end, rest)) if !rest.is_empty() => format!("{} {last} {end}", rest.join(", ")),
    _ => ticked.concat(),
  }
}

/// The names of the context's fields as a sentence lists them.
pub fn field_names() -> String {
  listed(&ContextField::ALL.iter().map(|field| field.name()).collect::<Vec<_>>(), "and")
}

/// The keys a test's `ctx({ ... })` takes as a sentence lists them: the fields a test may set, then the values it holds for a body.
pub fn mock_keys() -> String {
  let keys: Vec<&str> = ContextField::ALL.iter().filter(|field| field.mocked()).map(|field| field.name()).chain(BodyKind::mocked().iter().map(|extra| extra.name)).collect();
  listed(&keys, "and")
}

/// What a body test may import as a sentence lists it, one part for each kind of body a test runs.
pub fn test_imports() -> String {
  let each: Vec<String> = BodyKind::ALL
    .iter()
    .filter(|kind| kind.tested())
    .map(|kind| match kind.exports() {
      Exports::Named(names) => format!("{} from {}", listed(names, "or"), listed(kind.files(), "or")),
      Exports::Any => format!("an export of {}", listed(kind.files(), "or")),
    })
    .collect();
  each.join(", ")
}
