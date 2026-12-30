//! What a name in a module is, resolved once per file: a construct a library
//! exports, a context the application created, that context's provider, the
//! module's own binding or an import the build does not read. A site that
//! recognises a construct asks what an expression means, so every spelling
//! TypeScript allows for reaching it (an alias, a namespace, a re-export, a
//! module-level `const`) is one meaning, and a local that shadows an import is
//! none.

use std::collections::HashMap;
use std::rc::Rc;

use snapfire_fsr_ir::ast::Expr;
use snapfire_fsr_ir::Reach;
use oxc_ast::ast as js;

/// Which of FSR's standard-library roots a module object or member was imported from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
  /// `@snapfire/fsr/client`: what a server render and the browser both run.
  Client,
  /// `@snapfire/fsr/host`: what every host body runs.
  Host,
  /// `@snapfire/fsr/terminal`: what only a terminal program runs.
  Terminal,
}

impl Side {
  pub fn root(self) -> &'static str {
    match self {
      Side::Client => CLIENT_ROOT,
      Side::Host => HOST_ROOT,
      Side::Terminal => TERMINAL_ROOT,
    }
  }

  /// Whether a standard member of `module` with `reach` is under this side.
  pub fn holds(self, module: &str, reach: snapfire_fsr_ir::Reach) -> bool {
    use snapfire_fsr_ir::Reach;
    let terminal_module = TERMINAL_STD_MODULES.contains(&module);
    match self {
      Side::Client => !terminal_module && module != TERMINAL_MODULE && reach == Reach::Render,
      Side::Host => !terminal_module && module != TERMINAL_MODULE && matches!(reach, Reach::Render | Reach::Body),
      Side::Terminal => terminal_module,
    }
  }
}

/// `@snapfire/fsr`, which exports `native` alone.
pub const NATIVE_ROOT: &str = "@snapfire/fsr";
pub const CLIENT_ROOT: &str = "@snapfire/fsr/client";
pub const HOST_ROOT: &str = "@snapfire/fsr/host";
pub const TERMINAL_ROOT: &str = "@snapfire/fsr/terminal";
/// The client module whose `localeTag()` is the page's locale, which the browser compile gives a formatter written without one.
pub const PAGE_LOCALE_MODULE: &str = "@snapfire/fsr/client/intl";
/// The client module every `Intl` call in an application's browser code goes through, which answers a call the server made while it rendered a hydrating island with the server's result.
pub const INTL_REPLAY_MODULE: &str = "@snapfire/fsr/client/replay";
/// The standard modules only a terminal program has, under [`TERMINAL_ROOT`].
pub const TERMINAL_STD_MODULES: [&str; 2] = ["system", "clipboard"];

/// The module of the standard library table whose members the terminal root exports under their own names: `ms`, `stripAnsi` and the rest.
const TERMINAL_MODULE: &str = "terminal";

/// Members a side's module has that are not extensions, with what the build reads each as: `system.spawn` is an act the terminal runs.
const SIDE_OWN: [(Side, &str, &str, Construct); 1] = [(Side::Terminal, "system", "spawn", Construct::StdMember(Side::Terminal, "system", "spawn"))];

/// What the build reads `module.name` under `side` as.
fn construct_of(side: Side, module: &'static str, name: &'static str) -> Construct {
  SIDE_OWN.iter().find(|(s, m, n, _)| *s == side && *m == module && *n == name).map(|(_, _, _, c)| *c).unwrap_or(Construct::StdMember(side, module, name))
}

/// Whether `module.name` is under `side`.
fn side_has(side: Side, module: &str, name: &str) -> Option<(&'static str, &'static str)> {
  let member = snapfire_fsr_ir::STANDARD.iter().find(|m| m.module == module && m.name == name && m.platform.is_none() && side.holds(module, m.reach)).map(|m| (m.module, m.name));
  member.or_else(|| SIDE_OWN.iter().find(|(s, m, n, _)| *s == side && *m == module && *n == name).map(|(_, m, n, _)| (*m, *n)))
}

/// Each standard module under `side`, with the members it holds there.
pub fn side_modules(side: Side) -> Vec<(&'static str, Vec<&'static str>)> {
  let mut out: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
  for member in snapfire_fsr_ir::STANDARD {
    if member.platform.is_some() || !side.holds(member.module, member.reach) {
      continue;
    }
    match out.iter_mut().find(|(m, _)| *m == member.module) {
      Some((_, names)) => names.push(member.name),
      None => out.push((member.module, vec![member.name])),
    }
  }
  for (_, module, name, _) in SIDE_OWN.iter().filter(|(s, _, _, _)| *s == side) {
    match out.iter_mut().find(|(m, _)| m == module) {
      Some((_, names)) => names.push(name),
      None => out.push((module, vec![name])),
    }
  }
  out
}

/// How an application writes `module.name` when no side has a member of that name: the platform's own spelling, which the build reads as the member. `None` for a member a side has and for a name the standard library does not know.
pub fn platform_spelling(module: &str, name: &str) -> Option<&'static str> {
  snapfire_fsr_ir::STANDARD.iter().find(|member| member.module == module && member.name == name).and_then(|member| member.platform)
}

/// The types a standard module's members are declared with, which the module exports beside them.
pub fn module_types(module: &str) -> &'static [&'static str] {
  match module {
    "text" => &["FrontMatterOptions"],
    "i18n" => &["Messages", "MessageKey", "TextKey", "MessageArgs", "MessageTags", "MessagePiece", "Rich", "Wrapped"],
    "file" => &["FileStat"],
    "content" => &["CollectionEntry", "InstallableApp"],
    "system" => &["SpawnOptions", "Spawned", "SpawnedInput", "SpawnedOutput"],
    _ => &[],
  }
}

/// The path that exports the standard type `name`: the host's module that declares it, else the terminal's, else the client's. `None` for a name no module exports.
pub fn type_home(name: &str) -> Option<&'static str> {
  [Side::Host, Side::Terminal, Side::Client].into_iter().find_map(|side| side_modules(side).into_iter().find(|(module, _)| module_types(module).contains(&name)).map(|(module, _)| module_path(side, module)))
}

/// `<root>/<module>` for every side and module, made once.
fn module_paths() -> &'static [(Side, &'static str, &'static str)] {
  static PATHS: std::sync::OnceLock<Vec<(Side, &'static str, &'static str)>> = std::sync::OnceLock::new();
  PATHS.get_or_init(|| {
    let mut paths = Vec::new();
    for side in [Side::Client, Side::Host, Side::Terminal] {
      for (module, _) in side_modules(side) {
        let path: &'static str = Box::leak(format!("{}/{module}", side.root()).into_boxed_str());
        paths.push((side, module, path));
      }
    }
    paths
  })
}

fn module_path(side: Side, module: &'static str) -> &'static str {
  module_paths().iter().find(|(s, m, _)| *s == side && *m == module).map(|(_, _, path)| *path).expect("a module some side holds")
}

/// The side and module a `<root>/<module>` specifier names.
pub(crate) fn side_module_of(source: &str) -> Option<(Side, &'static str)> {
  module_paths().iter().find(|(_, _, path)| *path == source).map(|(side, module, _)| (*side, *module))
}

/// Why `module.name` is not under `side` and where it is, for a refusal.
pub(crate) fn absent(side: Side, module: &str, name: &str) -> (String, Option<String>) {
  let key = format!("{module}.{name}");
  if let Some(member) = platform_spelled(module, name) {
    return (format!("`{module}` from `{}` is the standard module, which shadows the platform's `{module}` here and does not run `{}` on this side; import the module under another name to reach the platform's", side.root(), member.platform.unwrap_or_default()), None);
  }
  let Some(member) = snapfire_fsr_ir::STANDARD.iter().find(|m| m.module == module && m.name == name) else {
    return (format!("`{key}` is not a member of the standard library"), None);
  };
  if let Some(platform) = member.platform {
    return (format!("`{key}` is not imported: write `{platform}`, which needs no import"), None);
  }
  let home = [Side::Client, Side::Host, Side::Terminal].into_iter().find(|s| s.holds(module, member.reach));
  match home {
    Some(Side::Host) if side == Side::Client => (
      format!("`{key}` is not in `{CLIENT_ROOT}`: it runs only in a host. Read it in the route's loader `page.loader.ts` from `{HOST_ROOT}` and pass it to the page as a prop"),
      Some(format!("import {{ {module} }} from \"{HOST_ROOT}\";\nexport async function load() {{\n  return {{ value: {key}(/* ... */) }};\n}}")),
    ),
    Some(home) => (format!("`{key}` is not in `{}`; it is in `{}`", side.root(), home.root()), None),
    None => (format!("`{key}` is not in `{}`", side.root()), None),
  }
}

/// The member of `module` written for the platform's `<module>.<name>(...)`, which a standard module named as the platform's global answers too: `crypto.randomUUID()` beside `crypto` from a side.
fn platform_spelled(module: &str, name: &str) -> Option<&'static snapfire_fsr_ir::Member> {
  let spelled = format!("{module}.{name}(");
  snapfire_fsr_ir::STANDARD.iter().find(|m| m.module == module && m.platform.is_some_and(|form| form.starts_with(&spelled)))
}

/// Why `export` from `source` is not a standard module there: the platform forms its members are written as, or the side that holds it. `source` is a side's root and `export` a module it does not hold, or `source` is `<root>/<module>` for one.
pub(crate) fn module_absent(source: &str, export: &str) -> Option<String> {
  let sides = [Side::Client, Side::Host, Side::Terminal];
  let (side, module) = match sides.into_iter().find(|s| s.root() == source) {
    Some(side) => (side, export),
    None => sides.into_iter().find_map(|s| source.strip_prefix(s.root()).and_then(|rest| rest.strip_prefix('/')).map(|module| (s, module)))?,
  };
  let members: Vec<&snapfire_fsr_ir::Member> = snapfire_fsr_ir::STANDARD.iter().filter(|m| m.module == module).collect();
  if members.is_empty() || side_modules(side).iter().any(|(m, _)| *m == module) {
    return None;
  }
  let forms: Vec<String> = members.iter().filter(|m| side.holds(module, m.reach)).filter_map(|m| m.platform).map(|form| format!("`{form}`")).collect();
  if !forms.is_empty() {
    let listed = match forms.split_last() {
      Some((last, [])) => last.clone(),
      Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
      None => String::new(),
    };
    return Some(format!("`{module}` is not in `{}`: its members are the platform's own forms, which need no import: {listed}", side.root()));
  }
  let home = sides.into_iter().find(|s| side_modules(*s).iter().any(|(m, _)| *m == module))?;
  Some(format!("`{module}` is not in `{}`; it is in `{}`", side.root(), home.root()))
}

/// A library construct the build lowers, under the name its library exports it as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Construct {
  /// A standard module as a whole, imported from a side's root (`import { intl } from "@snapfire/fsr/client"`) or as a namespace (`import * as intl from "@snapfire/fsr/client/intl"`).
  StdModule(Side, &'static str),
  /// One standard member, `module.name`, imported by name from a side.
  StdMember(Side, &'static str, &'static str),
  /// A hook, by React's name for it: `useState`, `useContext`, `use`.
  Hook(&'static str),
  /// `createContext`; `react` when it is React's, whose providers the browser mounts.
  CreateContext { react: bool },
  /// A placement the build lowers itself: `Island`, `island`, `Link`, `Slot`, `Picture`, `Mount`, `Embed` or the retired `tree`.
  Placement(&'static str),
  /// The store's `key`, which names a store key by its string.
  StoreKey,
  /// A store key the client exports, by the string it holds: `online`, `updateReady` and `installable`.
  NamedKey(&'static str),
  /// The store's `derive`, which computes a key from its sources.
  Derive,
  /// A call the store exports that a handler may make: `set`, `clear`, `transaction` or `optimistic`.
  StoreCall(&'static str),
  /// `action` or `fail` from the server tier.
  Server(&'static str),
  /// The client's `action("id")`, a handler's reference to an action by its id.
  ClientAction,
  /// An export of the standard library: `t`, `native`, `localeTag` or a member module such as `text`.
  Std(&'static str),
  /// A Vue composition function the Vue front end lowers: `ref`, `computed`, `provide`, `inject` and the rest.
  Vue(&'static str),
  /// The `actions` object of the client module the build generates, whose property paths are action ids.
  GeneratedActions,
  /// React's `lazy` or Vue's `defineAsyncComponent`: a component the browser loads on demand, which the server renders like any other since the build knows the module.
  AsyncComponent,
  /// `clsx` or `classnames`, which join class names.
  ClassNames,
  /// The client's `is(value, tag)`: whether a union value carries that tag.
  TagIs,
  /// A package export the build answers with a member of the standard library, `terminal.ms` for `ms`'s default export: a call to it is a call to that member, under the member's reach.
  Extension(&'static str),
  /// The terminal primitive `emit(kind, value)`, `Builtin::Emit`.
  Emit,
  /// The terminal primitive `suspendTerminal(f)`.
  Suspend,
  /// React's `Children`, of which the build reads the count of a component's own children.
  Children,
  /// React's `cloneElement`.
  CloneElement,
  /// `react-dom`'s `createPortal`, which the browser alone shows: a portal is no part of the markup it hydrates.
  Portal,
  /// React's `isValidElement`.
  IsValidElement,
  /// React's `Suspense` or `Activity`, which the server writes as a boundary around its children.
  Boundary(&'static str),
  /// `svelte/store`'s `writable`, `readable`, `readonly`, `derived` or `get`, `svelte/motion`'s `spring` or `tweened`, `svelte/transition`'s `crossfade` or `svelte`'s `createEventDispatcher`, `getContext` and `setContext`: a store is its value on the server.
  SvelteStore(&'static str),
  /// A class of `svelte/reactivity` or `svelte/motion`, named by what it is on the server: `Set`, `Map`, `Date` and `URLSearchParams` the built-ins Svelte's server entry exports, `Spring` and `Tween` an object holding its value as `current` and `target`.
  SvelteClass(&'static str),
}

/// The placements each module exports: the template dialect and each client adapter.
const PLACEMENTS: [(&str, &[&str]); 4] = [
  ("@snapfire/fsr/template", &["Island", "island", "Link", "Slot", "Picture", "Embed"]),
  ("@snapfire/fsr/client/react", &["Island", "island", "Link", "Slot", "Picture", "Mount", "Embed", "Place", "Await"]),
  ("@snapfire/fsr/client/vue", &["Link", "Picture", "Mount", "Embed", "Place"]),
  ("@snapfire/fsr/client/jsx-runtime", &["Island", "island", "Link", "Slot", "Picture", "Mount", "Embed", "Place"]),
];
/// FSR's own components, which an application imports in every framework; the build points the specifier at the importing file's framework.
pub const COMPONENTS_MODULE: &str = "@snapfire/fsr/components";
/// The template dialect's own API: `createContext`, `use` and the types a template's JSX is checked with.
pub const TEMPLATE_MODULE: &str = "@snapfire/fsr/template";

/// The module whose `config` and named exports are the deployment's `[public]` values, read anywhere.
pub const CONFIG_MODULE: &str = "@snapfire/fsr/config";
/// The components [`COMPONENTS_MODULE`] exports, which the build reads as placements.
pub const COMPONENTS: [&str; 6] = ["Link", "Picture", "Mount", "Embed", "Place", "Island"];
/// The modules FSR's terminal primitives are imported from: FSR's Ink and the primitives it is written over.
const TERMINAL_MODULES: [&str; 2] = [crate::terminal::INK_MODULE, "@snapfire/fsr/terminal/core"];

use snapfire_fsr_ir::{Field, Signature, Ty};

const ELEMENT: Ty = Ty::Named("ReactElement");

/// The terminal's primitives: what each name lowers to and the signatures it is declared with, the props types `BoxProps`, `TextProps` and `Key` written beside them.
const TERMINAL_PRIMITIVES: &[(&str, Construct, &[Signature])] = &[
  ("Box", Construct::Placement("Box"), &[Signature { doc: "Ink's `Box`: lays its children out with flexbox and draws its border.", generics: &[], params: &[Field::required("props", Ty::Named("BoxProps"))], returns: ELEMENT }]),
  ("Text", Construct::Placement("Text"), &[Signature { doc: "Ink's `Text`: draws its text and nested `Text` in its style.", generics: &[], params: &[Field::required("props", Ty::Named("TextProps"))], returns: ELEMENT }]),
  ("Newline", Construct::Placement("Newline"), &[Signature { doc: "`count` line breaks inside a `Text`, one unless given.", generics: &[], params: &[Field::required("props", Ty::Object(&[Field::optional("count", Ty::Number)]))], returns: ELEMENT }]),
  ("Spacer", Construct::Placement("Spacer"), &[Signature { doc: "A box that grows to fill the space its parent leaves.", generics: &[], params: &[], returns: ELEMENT }]),
  ("Transformed", Construct::Placement("Transformed"), &[Signature { doc: "Text the terminal reports the lines of under `id` and draws as `shown` once it is given: what Ink's `Transform` is written over.", generics: &[], params: &[Field::required("props", Ty::Object(&[Field::required("id", Ty::String), Field::optional("shown", Ty::String), Field::optional("children", Ty::Unknown)]))], returns: ELEMENT }]),
  (
    "useInput",
    Construct::Hook("useInput"),
    &[Signature {
      doc: "Runs `handler` on each key the terminal reads while `isActive` holds.",
      generics: &[],
      params: &[
        Field::required("handler", Ty::Function(&[Field::required("input", Ty::String), Field::required("key", Ty::Named("Key"))], &Ty::Void)),
        Field::optional("options", Ty::Object(&[Field::optional("isActive", Ty::Boolean)])),
      ],
      returns: Ty::Void,
    }],
  ),
  ("emit", Construct::Emit, &[Signature { doc: "Hands the terminal `value` under `key` for this render.", generics: &[], params: &[Field::required("key", Ty::String), Field::required("value", Ty::Unknown)], returns: Ty::Void }]),
  (
    "suspendTerminal",
    Construct::Suspend,
    &[Signature { doc: "Gives the terminal up while the promise `run` returns is pending, then takes it back.", generics: &["T"], params: &[Field::required("run", Ty::Function(&[], &Ty::Promise(&Ty::Named("T"))))], returns: Ty::Promise(&Ty::Named("T")) }],
  ),
  (
    "useAnimation",
    Construct::Hook("useAnimation"),
    &[Signature {
      doc: "A frame count that steps every `interval` milliseconds (100 unless given) while `isActive` holds, with the milliseconds it stands for.",
      generics: &[],
      params: &[Field::optional("options", Ty::Object(&[Field::optional("interval", Ty::Number), Field::optional("isActive", Ty::Boolean)]))],
      returns: Ty::Object(&[Field::required("frame", Ty::Number), Field::required("time", Ty::Number)]),
    }],
  ),
];

/// Each terminal primitive's name with the signatures it is declared with.
pub fn terminal_primitives() -> impl Iterator<Item = (&'static str, &'static [Signature])> {
  TERMINAL_PRIMITIVES.iter().map(|(name, _, signatures)| (*name, *signatures))
}

/// The adapters every hook of [`ADDRESS_HOOKS`] comes from.
pub const ADAPTER_MODULES: [&str; 3] = ["@snapfire/fsr/client/react", crate::vue::VUE_CLIENT, crate::svelte::SVELTE_CLIENT];

/// The hooks that read the request the address bar names, each with the context field a loader reads the same value as.
pub const ADDRESS_HOOKS: [(&str, &str); 3] = [("usePath", "path"), ("useQuery", "query"), ("useParams", "params")];

/// What the server renders a call of `hook` as: the request's path, its query whole or its params whole. None for a hook that is not one of [`ADDRESS_HOOKS`].
pub fn address_hook(hook: &str) -> Option<snapfire_fsr_ir::ast::Expr> {
  use snapfire_fsr_ir::ast::Expr;
  match ADDRESS_HOOKS.iter().find(|(name, _)| *name == hook)?.1 {
    "path" => Some(Expr::Path),
    "query" => Some(Expr::QueryAll),
    "params" => Some(Expr::ParamsAll),
    _ => None,
  }
}

fn rows() -> &'static [(&'static str, &'static str, Construct)] {
  static ROWS: std::sync::OnceLock<Vec<(&'static str, &'static str, Construct)>> = std::sync::OnceLock::new();
  ROWS.get_or_init(|| {
    let mut rows: Vec<(&'static str, &'static str, Construct)> = LIBRARY.to_vec();
    for member in snapfire_fsr_ir::STANDARD.iter().filter(|member| member.module == TERMINAL_MODULE) {
      let extension: &'static str = Box::leak(format!("{TERMINAL_MODULE}.{}", member.name).into_boxed_str());
      rows.push((TERMINAL_ROOT, member.name, Construct::Extension(extension)));
    }
    for (module, names) in PLACEMENTS {
      rows.extend(names.iter().chain(REFUSED_EXPORTS).map(|name| (module, *name, Construct::Placement(name))));
    }
    for module in ADAPTER_MODULES {
      rows.extend(ADDRESS_HOOKS.iter().map(|(hook, _)| (module, *hook, Construct::Hook(hook))));
    }
    rows.extend(COMPONENTS.iter().map(|name| (COMPONENTS_MODULE, *name, Construct::Placement(name))));
    for module in TERMINAL_MODULES {
      rows.extend(TERMINAL_PRIMITIVES.iter().map(|(name, construct, _)| (module, *name, *construct)));
    }
    for side in [Side::Client, Side::Host, Side::Terminal] {
      for (module, names) in side_modules(side) {
        rows.push((side.root(), module, Construct::StdModule(side, module)));
        let path = module_path(side, module);
        rows.extend(names.iter().map(|name| (path, *name, construct_of(side, module, name))));
      }
    }
    for side in [Side::Client, Side::Host, Side::Terminal] {
      rows.extend(root_members(side).iter().map(|(name, module)| (side.root(), *name, Construct::StdMember(side, module, name))));
    }
    rows.push((NATIVE_ROOT, "native", Construct::Std("native")));
    for server in HOST_FUNCTIONS {
      rows.push((HOST_ROOT, server, Construct::Server(server)));
    }
    let react_hooks: Vec<(&'static str, Construct)> = LIBRARY.iter().filter(|(m, _, c)| *m == "react" && matches!(c, Construct::Hook(_))).map(|(_, e, c)| (*e, *c)).collect();
    for module in ["preact/hooks", "preact/compat"] {
      rows.extend(react_hooks.iter().map(|(export, construct)| (module, *export, *construct)));
    }
    rows
  })
}

/// The members of a standard module that a side's root exports under their own names, each with its module: `t` and `rich` of `i18n` under the client and the host and `localeTag` of `intl` under the client.
pub fn root_members(side: Side) -> &'static [(&'static str, &'static str)] {
  match side {
    Side::Client => &[("t", "i18n"), ("rich", "i18n"), ("localeTag", "intl")],
    Side::Host => &[("t", "i18n"), ("rich", "i18n")],
    Side::Terminal => &[],
  }
}

/// The functions `@snapfire/fsr/host` exports that the build reads as its own: `action`, which the generated host module declares, and the six the authoring declarations do.
pub const HOST_FUNCTIONS: [&str; 8] = ["action", "fail", "notice", "redirect", "after", "taint", "env", "cached"];

/// Every export of a library the build gives a meaning, as the module and the name it is imported under.
pub fn library_exports() -> impl Iterator<Item = (&'static str, &'static str)> {
  rows().iter().map(|(module, export, _)| (*module, *export))
}

/// The names the build recognises under a module that does not export them, each a spelling it refuses with a message of its own: `tree`, an island tree written as a call.
pub const REFUSED_EXPORTS: &[&str] = &["tree"];

/// The string the store key `name` of `@snapfire/fsr/client` holds, which `useStore` reads it as. `None` for a name that is no store key of the client.
pub fn named_key(name: &str) -> Option<&'static str> {
  LIBRARY.iter().find_map(|(module, export, construct)| match construct {
    Construct::NamedKey(key) if *module == CLIENT_ROOT && *export == name => Some(*key),
    _ => None,
  })
}

/// Every library export the build gives a meaning, by module and export name.
pub(crate) const LIBRARY: &[(&str, &str, Construct)] = &[
  ("react", "createContext", Construct::CreateContext { react: true }),
  ("react", "useState", Construct::Hook("useState")),
  ("react", "useReducer", Construct::Hook("useReducer")),
  ("react", "useMemo", Construct::Hook("useMemo")),
  ("react", "useRef", Construct::Hook("useRef")),
  ("react", "useCallback", Construct::Hook("useCallback")),
  ("react", "useContext", Construct::Hook("useContext")),
  ("react", "use", Construct::Hook("use")),
  ("react", "useEffect", Construct::Hook("useEffect")),
  ("react", "useLayoutEffect", Construct::Hook("useLayoutEffect")),
  ("react", "useInsertionEffect", Construct::Hook("useInsertionEffect")),
  ("react", "useDebugValue", Construct::Hook("useDebugValue")),
  ("react", "useImperativeHandle", Construct::Hook("useImperativeHandle")),
  ("react", "useId", Construct::Hook("useId")),
  ("react", "useTransition", Construct::Hook("useTransition")),
  ("react", "useDeferredValue", Construct::Hook("useDeferredValue")),
  ("react", "useSyncExternalStore", Construct::Hook("useSyncExternalStore")),
  ("react", "useOptimistic", Construct::Hook("useOptimistic")),
  ("react", "useActionState", Construct::Hook("useActionState")),
  ("react", "useEffectEvent", Construct::Hook("useEffectEvent")),
  ("react", "lazy", Construct::AsyncComponent),
  ("react-dom", "createPortal", Construct::Portal),
  ("react-dom", "useFormStatus", Construct::Hook("useFormStatus")),
  ("@snapfire/fsr/client/react", "useStore", Construct::Hook("useStore")),
  ("@snapfire/fsr/client/react", "useLocale", Construct::Hook("useLocale")),
  ("@snapfire/fsr/client/react", "useLocales", Construct::Hook("useLocales")),
  ("@snapfire/fsr/client/react", "useLinkStatus", Construct::Hook("useLinkStatus")),
  ("@snapfire/fsr/client/react", "useHoisted", Construct::Hook("useHoisted")),
  ("@snapfire/fsr/template", "createContext", Construct::CreateContext { react: false }),
  ("@snapfire/fsr/template", "use", Construct::Hook("use")),
  ("@snapfire/fsr/client/vue", "useStore", Construct::Hook("useStore")),
  ("@snapfire/fsr/client/vue", "useLocale", Construct::Hook("useLocale")),
  ("@snapfire/fsr/client/vue", "useLocales", Construct::Hook("useLocales")),
  ("@snapfire/fsr/client/vue", "useLinkStatus", Construct::Hook("useLinkStatus")),
  ("@snapfire/fsr/client/svelte", "useStore", Construct::Hook("useStore")),
  ("@snapfire/fsr/client/svelte", "useLocale", Construct::Hook("useLocale")),
  ("@snapfire/fsr/client/svelte", "useLocales", Construct::Hook("useLocales")),
  ("@snapfire/fsr/client/svelte", "useLinkStatus", Construct::Hook("useLinkStatus")),
  ("@snapfire/fsr/client/svelte", "link", Construct::Placement("link")),
  ("@snapfire/fsr/client/svelte", "picture", Construct::Placement("picture")),
  ("@snapfire/fsr/client/svelte", "embed", Construct::Placement("embed")),
  ("@snapfire/fsr/client/svelte", "island", Construct::Placement("island")),
  ("@snapfire/fsr/client/store", "key", Construct::StoreKey),
  ("@snapfire/fsr/client", "key", Construct::StoreKey),
  ("@snapfire/fsr/client", "online", Construct::NamedKey("sf/online")),
  ("@snapfire/fsr/client", "updateReady", Construct::NamedKey("sf/update-ready")),
  ("@snapfire/fsr/client", "installable", Construct::NamedKey("sf/installable")),
  ("@snapfire/fsr/client/store", "derive", Construct::Derive),
  ("@snapfire/fsr/client", "derive", Construct::Derive),
  ("@snapfire/fsr/client/store", "set", Construct::StoreCall("set")),
  ("@snapfire/fsr/client", "set", Construct::StoreCall("set")),
  ("@snapfire/fsr/client/store", "clear", Construct::StoreCall("clear")),
  ("@snapfire/fsr/client", "clear", Construct::StoreCall("clear")),
  ("@snapfire/fsr/client/store", "transaction", Construct::StoreCall("transaction")),
  ("@snapfire/fsr/client", "transaction", Construct::StoreCall("transaction")),
  ("@snapfire/fsr/client/store", "optimistic", Construct::StoreCall("optimistic")),
  ("@snapfire/fsr/client", "optimistic", Construct::StoreCall("optimistic")),
  ("@snapfire/fsr/client", "action", Construct::ClientAction),
  ("@snapfire/fsr/client", "is", Construct::TagIs),
  ("vue", "ref", Construct::Vue("ref")),
  ("vue", "shallowRef", Construct::Vue("shallowRef")),
  ("vue", "computed", Construct::Vue("computed")),
  ("vue", "reactive", Construct::Vue("reactive")),
  ("vue", "shallowReactive", Construct::Vue("shallowReactive")),
  ("vue", "readonly", Construct::Vue("readonly")),
  ("vue", "unref", Construct::Vue("unref")),
  ("vue", "toValue", Construct::Vue("toValue")),
  ("vue", "onMounted", Construct::Vue("onMounted")),
  ("vue", "onBeforeMount", Construct::Vue("onBeforeMount")),
  ("vue", "onUnmounted", Construct::Vue("onUnmounted")),
  ("vue", "onBeforeUnmount", Construct::Vue("onBeforeUnmount")),
  ("vue", "onUpdated", Construct::Vue("onUpdated")),
  ("vue", "onBeforeUpdate", Construct::Vue("onBeforeUpdate")),
  ("vue", "onActivated", Construct::Vue("onActivated")),
  ("vue", "onDeactivated", Construct::Vue("onDeactivated")),
  ("vue", "watch", Construct::Vue("watch")),
  ("vue", "watchEffect", Construct::Vue("watchEffect")),
  ("vue", "watchPostEffect", Construct::Vue("watchPostEffect")),
  ("vue", "watchSyncEffect", Construct::Vue("watchSyncEffect")),
  ("vue", "nextTick", Construct::Vue("nextTick")),
  ("vue", "provide", Construct::Vue("provide")),
  ("vue", "inject", Construct::Vue("inject")),
  ("vue", "defineAsyncComponent", Construct::AsyncComponent),
  ("vue", "defineComponent", Construct::Vue("defineComponent")),
  ("react", "Children", Construct::Children),
  ("react", "cloneElement", Construct::CloneElement),
  ("react", "isValidElement", Construct::IsValidElement),
  ("react", "Suspense", Construct::Boundary("Suspense")),
  ("react", "Activity", Construct::Boundary("Activity")),
  ("clsx", "clsx", Construct::ClassNames),
  ("clsx", "default", Construct::ClassNames),
  ("classnames", "default", Construct::ClassNames),
  ("svelte/store", "writable", Construct::SvelteStore("writable")),
  ("svelte/store", "readable", Construct::SvelteStore("readable")),
  ("svelte/store", "readonly", Construct::SvelteStore("readonly")),
  ("svelte/store", "derived", Construct::SvelteStore("derived")),
  ("svelte/store", "get", Construct::SvelteStore("get")),
  ("svelte", "createEventDispatcher", Construct::SvelteStore("createEventDispatcher")),
  ("svelte", "getContext", Construct::SvelteStore("getContext")),
  ("svelte", "setContext", Construct::SvelteStore("setContext")),
  ("svelte/motion", "spring", Construct::SvelteStore("spring")),
  ("svelte/motion", "tweened", Construct::SvelteStore("tweened")),
  ("svelte/motion", "Spring", Construct::SvelteClass("Spring")),
  ("svelte/motion", "Tween", Construct::SvelteClass("Tween")),
  ("svelte/transition", "crossfade", Construct::SvelteStore("crossfade")),
  ("svelte/reactivity", "SvelteSet", Construct::SvelteClass("Set")),
  ("svelte/reactivity", "SvelteMap", Construct::SvelteClass("Map")),
  ("svelte/reactivity", "SvelteDate", Construct::SvelteClass("Date")),
  ("svelte/reactivity", "SvelteURLSearchParams", Construct::SvelteClass("URLSearchParams")),
];

/// Whether `module` is one the table speaks for, so an export it does not list is a library value the build does not read rather than the application's.
/// A framework's modules that are plain functions with one file for the server and the browser. The build reads each from the copy the application vendors.
pub const READ_FROM_VENDOR: [&str; 1] = ["svelte/easing"];

pub(crate) fn is_library(module: &str) -> bool {
  rows().iter().any(|(m, _, _)| *m == module)
}

pub(crate) fn library(module: &str, export: &str) -> Option<Construct> {
  rows().iter().find(|(m, e, _)| *m == module && *e == export).map(|(_, _, c)| *c)
}

/// What a library module's namespace holds: each export the table lists.
pub(crate) fn library_namespace(module: &str) -> Rc<HashMap<String, Meaning>> {
  Rc::new(rows().iter().filter(|(m, _, _)| *m == module).map(|(_, e, c)| ((*e).to_owned(), Meaning::Library(*c))).collect())
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Meaning {
  Library(Construct),
  /// A namespace import, or a library's default import read as one: what each member means.
  Namespace(Rc<HashMap<String, Meaning>>),
  /// A context the application created at `file#name`, with its default lowered and whether React's `createContext` made it.
  Context { id: String, default: Expr, react: bool },
  /// The provider of the context `id`, as `X.Provider` or `const P = X.Provider` names it.
  Provider { id: String, react: bool },
  /// A binding the application declares that is none of the above, a component, a helper or a value, by the file that declares it and the name it is declared under there: `default` for a default export.
  Own { file: String, name: String },
  /// The default import of an image, a font, a media file or a CSS module, by the specifier it was imported from. A namespace import of a CSS module is one too.
  Asset { source: String },
  /// One class imported by name from a CSS module, by the module's specifier.
  StyleClass { source: String, class: String },
  /// An import from [`CONFIG_MODULE`]: `config` whole as `None`, one `[public]` key's value by its name.
  Config(Option<String>),
  /// An import from a package the table does not speak for.
  Foreign,
  /// A standard member a side does not have, by the side it was asked of.
  StdAbsent { side: Side, module: &'static str, name: String },
}

impl Meaning {
  /// What `.name` of this means.
  pub(crate) fn member(&self, name: &str) -> Option<Meaning> {
    match self {
      Meaning::Namespace(members) => members.get(name).cloned(),
      Meaning::Library(Construct::StdModule(side, module)) => Some(
        side_has(*side, module, name)
          .map(|(m, n)| Meaning::Library(construct_of(*side, m, n)))
          .or_else(|| platform_spelled(module, name).filter(|m| side.holds(module, m.reach)).map(|m| Meaning::Library(Construct::StdMember(*side, m.module, m.name))))
          .unwrap_or_else(|| Meaning::StdAbsent { side: *side, module, name: name.to_owned() }),
      ),
      Meaning::Context { id, react, .. } if name == "Provider" => Some(Meaning::Provider { id: id.clone(), react: *react }),
      _ => None,
    }
  }

  /// The provider a tag naming this is: a context's own, React 19's `<Theme value>`, or a provider itself.
  pub(crate) fn as_provider(&self) -> Option<(&str, bool)> {
    match self {
      Meaning::Context { id, react, .. } | Meaning::Provider { id, react } => Some((id, *react)),
      _ => None,
    }
  }

  pub(crate) fn hook(&self) -> Option<&'static str> {
    match self {
      Meaning::Library(Construct::Hook(name)) => Some(name),
      _ => None,
    }
  }

  /// The store's handler call this is: `set`, `clear`, `transaction` or `optimistic`.
  pub(crate) fn store_call(&self) -> Option<&'static str> {
    match self {
      Meaning::Library(Construct::StoreCall(name)) => Some(name),
      _ => None,
    }
  }

  /// The standard member and side this names.
  pub(crate) fn std_member(&self) -> Option<(Side, &'static str, &'static str)> {
    match self {
      Meaning::Library(Construct::StdMember(side, module, name)) => Some((*side, module, name)),
      _ => None,
    }
  }

  pub(crate) fn std(&self) -> Option<&'static str> {
    match self {
      Meaning::Library(Construct::Std(name)) => Some(name),
      _ => None,
    }
  }

  pub(crate) fn vue(&self) -> Option<&'static str> {
    match self {
      Meaning::Library(Construct::Vue(name)) => Some(name),
      _ => None,
    }
  }

  /// Where the application declares this: the file and the name there.
  pub(crate) fn origin(&self) -> Option<(&str, &str)> {
    match self {
      Meaning::Own { file, name } => Some((file, name)),
      _ => None,
    }
  }

  pub(crate) fn placement(&self) -> Option<&'static str> {
    match self {
      Meaning::Library(Construct::Placement(name)) => Some(name),
      _ => None,
    }
  }
}

/// The meanings of one file's module-level names and exports.
#[derive(Default)]
pub(crate) struct Meanings {
  /// Which binding each identifier of the file names: an identifier bound at module level has a meaning here, one bound anywhere else names a local.
  pub(crate) scope: Option<Rc<crate::scope::Scope>>,
  pub(crate) bindings: HashMap<String, Meaning>,
  pub(crate) exports: HashMap<String, Meaning>,
}

impl std::fmt::Debug for Meanings {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Meanings").field("bindings", &self.bindings).field("exports", &self.exports).finish()
  }
}

impl Meanings {
  /// These meanings read against `scope`, the scopes of another parse of the same text.
  pub(crate) fn with_scope(&self, scope: Rc<crate::scope::Scope>) -> Self {
    Self { scope: Some(scope), bindings: self.bindings.clone(), exports: self.exports.clone() }
  }

  /// What `id` is bound to in the file.
  pub(crate) fn ctxt(&self, id: &js::IdentifierReference) -> crate::Ctxt {
    match &self.scope {
      Some(scope) => scope.of(id),
      None => crate::Ctxt::Written,
    }
  }

  /// Whether `callee` is `want` from the server tier, or the bare name with nothing in the module binding it.
  pub(crate) fn names_server(&self, callee: &js::Expression, want: &str) -> bool {
    if self.of_expr(callee).as_ref().is_some_and(|meant| matches!(meant, Meaning::Library(Construct::Server(name)) if *name == want)) {
      return true;
    }
    matches!(callee, js::Expression::Identifier(id) if self.ctxt(id) == crate::Ctxt::Unresolved && id.name.as_str() == want)
  }

  /// What `id` names where it is written: a module-level name's meaning, `None` for a local or a name nothing binds.
  pub(crate) fn of_ident(&self, id: &js::IdentifierReference) -> Option<&Meaning> {
    (self.ctxt(id) == crate::Ctxt::Top).then(|| self.bindings.get(id.name.as_str())).flatten()
  }

  /// Whether `callee` is the standard `system.spawn`: from `@snapfire/fsr/terminal`, its `system` path or the old standard module.
  pub(crate) fn names_spawn(&self, callee: &js::Expression) -> bool {
    if self.of_expr(callee).and_then(|m| m.std_member()).is_some_and(|(_, module, name)| module == "system" && name == "spawn") {
      return true;
    }
    let js::Expression::StaticMemberExpression(member) = bare(callee) else { return false };
    member.property.name.as_str() == "spawn" && self.of_expr(&member.object) == Some(Meaning::Library(Construct::Std("system")))
  }

  pub(crate) fn of_expr(&self, expr: &js::Expression) -> Option<Meaning> {
    match expr {
      js::Expression::Identifier(id) => self.of_ident(id).cloned(),
      js::Expression::StaticMemberExpression(member) => self.of_expr(&member.object)?.member(member.property.name.as_str()),
      js::Expression::ParenthesizedExpression(p) => self.of_expr(&p.expression),
      js::Expression::TSAsExpression(e) => self.of_expr(&e.expression),
      js::Expression::TSNonNullExpression(e) => self.of_expr(&e.expression),
      js::Expression::TSSatisfiesExpression(e) => self.of_expr(&e.expression),
      _ => None,
    }
  }

  /// What a JSX tag names, an identifier or a member chain of any depth.
  pub(crate) fn of_tag(&self, name: &js::JSXElementName) -> Option<Meaning> {
    fn object(m: &Meanings, obj: &js::JSXMemberExpressionObject) -> Option<Meaning> {
      match obj {
        js::JSXMemberExpressionObject::IdentifierReference(id) => m.of_ident(id).cloned(),
        js::JSXMemberExpressionObject::MemberExpression(inner) => object(m, &inner.object)?.member(inner.property.name.as_str()),
        js::JSXMemberExpressionObject::ThisExpression(_) => None,
      }
    }
    match name {
      js::JSXElementName::IdentifierReference(id) => self.of_ident(id).cloned(),
      js::JSXElementName::MemberExpression(m) => object(self, &m.object)?.member(m.property.name.as_str()),
      js::JSXElementName::Identifier(_) | js::JSXElementName::NamespacedName(_) | js::JSXElementName::ThisExpression(_) => None,
    }
  }
}

/// `expr` without the parentheses and the TypeScript wrappers around it, `(x as T)` and `x satisfies T` read as `x`.
pub(crate) fn bare<'e, 'a>(expr: &'e js::Expression<'a>) -> &'e js::Expression<'a> {
  match expr {
    js::Expression::ParenthesizedExpression(p) => bare(&p.expression),
    js::Expression::TSAsExpression(e) => bare(&e.expression),
    js::Expression::TSNonNullExpression(e) => bare(&e.expression),
    js::Expression::TSSatisfiesExpression(e) => bare(&e.expression),
    js::Expression::TSTypeAssertion(e) => bare(&e.expression),
    other => other,
  }
}

/// A name a statement binds to a module's export through an awaited `import()`: `const { a, default: B } = await import("m")`, `const m = await import("m")` or `const [{ a }, { default: B }] = await Promise.all([import("m"), import("n")])`, each pattern matched to its import by position.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportBinding {
  /// The local name bound.
  pub local: String,
  /// The module specifier as written.
  pub source: String,
  /// The export bound, `default` for a default import; `None` when the local is the module whole.
  pub imported: Option<String>,
}

/// The import bindings `stmt` makes through awaited dynamic imports; empty for any other statement.
pub fn awaited_imports(stmt: &js::Statement) -> Vec<ImportBinding> {
  let js::Statement::VariableDeclaration(var) = stmt else { return Vec::new() };
  let mut out = Vec::new();
  for decl in &var.declarations {
    let Some(init) = &decl.init else { continue };
    let js::Expression::AwaitExpression(awaited) = bare(init) else { continue };
    match bare(&awaited.argument) {
      js::Expression::ImportExpression(import) => {
        if let Some(source) = imported_source(import) {
          bind(&decl.id, &source, &mut out);
        }
      }
      js::Expression::CallExpression(call) => {
        if let Some(sources) = promise_all(call) {
          if let js::BindingPattern::ArrayPattern(array) = &decl.id {
            for (element, source) in array.elements.iter().zip(sources) {
              if let Some(pat) = element.as_binding_pattern() {
                bind(pat, &source, &mut out);
              }
            }
          }
        }
      }
      _ => {}
    }
  }
  out
}

/// The specifier of `import("m")`.
fn imported_source(import: &js::ImportExpression) -> Option<String> {
  match bare(&import.source) {
    js::Expression::StringLiteral(s) => Some(crate::lossy(s.value)),
    _ => None,
  }
}

/// The specifiers of `Promise.all([import("m"), import("n")])` in order; `None` for any other call or an element that is not an `import()`.
fn promise_all(call: &js::CallExpression) -> Option<Vec<String>> {
  let js::Expression::StaticMemberExpression(member) = bare(&call.callee) else { return None };
  if !matches!(&member.object, js::Expression::Identifier(id) if id.name.as_str() == "Promise") || member.property.name.as_str() != "all" {
    return None;
  }
  let js::Expression::ArrayExpression(array) = bare(crate::syntax::arg_expr(call.arguments.first()?)) else { return None };
  array
    .elements
    .iter()
    .map(|element| match element.as_expression().map(bare) {
      Some(js::Expression::ImportExpression(import)) => imported_source(import),
      _ => None,
    })
    .collect()
}

fn bind(pat: &js::BindingPattern, source: &str, out: &mut Vec<ImportBinding>) {
  match pat {
    js::BindingPattern::BindingIdentifier(id) => out.push(ImportBinding { local: id.name.to_string(), source: source.to_owned(), imported: None }),
    js::BindingPattern::ObjectPattern(object) => {
      for prop in &object.properties {
        if prop.shorthand {
          let local = match &prop.value {
            js::BindingPattern::BindingIdentifier(id) => id,
            js::BindingPattern::AssignmentPattern(a) => match &a.left {
              js::BindingPattern::BindingIdentifier(id) => id,
              _ => continue,
            },
            _ => continue,
          };
          out.push(ImportBinding { local: local.name.to_string(), source: source.to_owned(), imported: Some(local.name.to_string()) });
          continue;
        }
        let Some(imported) = crate::prop_name(&prop.key, prop.key.is_computed()).filter(|_| !matches!(prop.key, js::PropertyKey::StaticNumericLiteral(_) | js::PropertyKey::NumericLiteral(_))) else { continue };
        if let js::BindingPattern::BindingIdentifier(local) = &prop.value {
          out.push(ImportBinding { local: local.name.to_string(), source: source.to_owned(), imported: Some(imported) });
        }
      }
    }
    _ => {}
  }
}

/// Platform spellings the build reads beside each member's own form, with the reach each lowers at.
const PLATFORM_ALSO: [(&str, Reach); 8] = [
  ("n.toLocaleString(locale, options)", Reach::Render),
  ("when.toLocaleDateString(locale, options)", Reach::Render),
  ("a.localeCompare(b, locale, options)", Reach::Render),
  ("new Date()", Reach::Body),
  ("new URL(href, base)", Reach::Render),
  ("new URLSearchParams(query)", Reach::Render),
  ("structuredClone(value)", Reach::Render),
  ("new Intl.Segmenter(locale, { granularity: \"grapheme\" }).segment(text)", Reach::Terminal),
];

/// The members whose platform form only a body writes, so a component never leaves it to the browser: a component writes the same call through another member.
const BODY_ONLY_FORMS: [(&str, &str); 3] = [("intl", "systemLocale"), ("server", "taint"), ("server", "env")];

fn runs_in(reach: Reach, platform: bool) -> &'static str {
  match reach {
    Reach::Render => "a server render, the browser and every host body",
    Reach::Body if platform => "every host body; in a component the browser fills it in",
    Reach::Body => "every host body",
    Reach::Terminal | Reach::Process | Reach::Later => "a terminal program",
  }
}

/// The reference the guides carry: each platform form the build reads, then each standard member with the paths it is under, and where each runs.
pub fn reference() -> String {
  let mut out = String::from("| Write | Import | Runs in |\n| --- | --- | --- |\n");
  for member in snapfire_fsr_ir::STANDARD.iter().filter(|m| m.platform.is_some()) {
    let component = !BODY_ONLY_FORMS.contains(&(member.module, member.name));
    out.push_str(&format!("| `{}` | none | {} |\n", member.platform.unwrap_or_default(), runs_in(member.reach, component)));
  }
  for (form, reach) in PLATFORM_ALSO {
    out.push_str(&format!("| `{form}` | none | {} |\n", runs_in(reach, true)));
  }
  let sides = [Side::Client, Side::Host, Side::Terminal];
  let mut seen: Vec<(&str, &str)> = Vec::new();
  for side in sides {
    for (module, names) in side_modules(side) {
      for name in names {
        if seen.contains(&(module, name)) {
          continue;
        }
        seen.push((module, name));
        let paths: Vec<String> = sides.into_iter().filter(|s| side_has(*s, module, name).is_some()).map(|s| format!("`{}`", module_path(s, module))).collect();
        let reach = snapfire_fsr_ir::standard_reach(module, name).unwrap_or(Reach::Process);
        out.push_str(&format!("| `{module}.{name}` | {} | {} |\n", paths.join(", "), runs_in(reach, false)));
      }
    }
  }
  for member in snapfire_fsr_ir::STANDARD.iter().filter(|m| m.module == TERMINAL_MODULE) {
    out.push_str(&format!("| `{}` | `{TERMINAL_ROOT}` | {} |\n", member.name, runs_in(member.reach, false)));
  }
  out
}
