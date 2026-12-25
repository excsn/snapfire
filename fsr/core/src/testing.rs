//! The names a body test writes, each in one table: what `fsr test` takes is read from it and the testing module declares it from the same rows.

use crate::context::listed;
use crate::value::{typed, Collection, Value};

macro_rules! named {
  ($(#[$meta:meta])* $ty:ident { $($variant:ident = $name:literal,)* }) => {
    $(#[$meta])*
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum $ty {
      $($variant,)*
    }

    impl $ty {
      pub const ALL: &'static [$ty] = &[$($ty::$variant,)*];

      pub fn name(self) -> &'static str {
        match self {
          $($ty::$variant => $name,)*
        }
      }

      pub fn from_name(name: &str) -> Option<$ty> {
        match name {
          $($name => Some($ty::$variant),)*
          _ => None,
        }
      }
    }
  };
}

named! {
  /// What a `test` and a `describe` take between their name and the call, in any order: `test.concurrent.skip(...)`. `each` and a test's `todo` are read apart.
  Modifier {
    Skip = "skip",
    Only = "only",
    Concurrent = "concurrent",
    Sequential = "sequential",
  }
}

named! {
  /// What a test file declares at its top or inside a `describe`.
  Declaration {
    Test = "test",
    It = "it",
    Xit = "xit",
    Xtest = "xtest",
    Fit = "fit",
    Describe = "describe",
    Xdescribe = "xdescribe",
    Fdescribe = "fdescribe",
    BeforeAll = "beforeAll",
    AfterAll = "afterAll",
    BeforeEach = "beforeEach",
    AfterEach = "afterEach",
  }
}

/// What a declaration makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Declares {
  Test,
  /// A `describe`, which holds tests, hooks and other groups.
  Group,
  /// A hook, which runs before or after the tests of its group, once for `all` or around each one.
  Hook { before: bool, all: bool },
}

/// How a declaration asks to run when no modifier says otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
  Run,
  Skip,
  Only,
}

impl Declaration {
  pub fn declares(self) -> Declares {
    match self {
      Declaration::Test | Declaration::It | Declaration::Xit | Declaration::Xtest | Declaration::Fit => Declares::Test,
      Declaration::Describe | Declaration::Xdescribe | Declaration::Fdescribe => Declares::Group,
      Declaration::BeforeAll => Declares::Hook { before: true, all: true },
      Declaration::AfterAll => Declares::Hook { before: false, all: true },
      Declaration::BeforeEach => Declares::Hook { before: true, all: false },
      Declaration::AfterEach => Declares::Hook { before: false, all: false },
    }
  }

  pub fn asks(self) -> Asks {
    match self {
      Declaration::Xit | Declaration::Xtest | Declaration::Xdescribe => Asks::Skip,
      Declaration::Fit | Declaration::Fdescribe => Asks::Only,
      Declaration::Test | Declaration::It | Declaration::Describe | Declaration::BeforeAll | Declaration::AfterAll | Declaration::BeforeEach | Declaration::AfterEach => Asks::Run,
    }
  }
}

/// What a body test's file name ends with.
pub const BODY_TEST_ENDING: &str = ".test.ts";

/// The module a body test imports its helpers from.
pub const BODY_TEST_MODULE: &str = "@snapfire/fsr/testing";

/// The module a spec imports its helpers from.
pub const SPEC_MODULE: &str = "@snapfire/fsr/client/testing";

/// The declarations a test file takes as a sentence lists them, with `last` before the final one.
pub fn declarations(last: &str) -> String {
  listed(&Declaration::ALL.iter().map(|declaration| declaration.name()).collect::<Vec<_>>(), last)
}

/// The modifiers a `test` and a `describe` take as a sentence lists them.
pub fn modifiers() -> String {
  listed(&Modifier::ALL.iter().map(|modifier| modifier.name()).collect::<Vec<_>>(), "and")
}

/// The methods of `assert` as a sentence lists them.
pub fn assert_methods() -> String {
  listed(&AssertMethod::ALL.iter().map(|method| method.name()).collect::<Vec<_>>(), "and")
}

named! {
  /// A method of a mock function.
  MockMethod {
    ReturnValue = "mockReturnValue",
    ReturnValueOnce = "mockReturnValueOnce",
    ResolvedValue = "mockResolvedValue",
    ResolvedValueOnce = "mockResolvedValueOnce",
    RejectedValue = "mockRejectedValue",
    RejectedValueOnce = "mockRejectedValueOnce",
    Implementation = "mockImplementation",
    ImplementationOnce = "mockImplementationOnce",
    Clear = "mockClear",
    Reset = "mockReset",
    Restore = "mockRestore",
  }
}

named! {
  /// A method of `assert`.
  AssertMethod {
    Ok = "ok",
    Equal = "equal",
    Match = "match",
    Rejects = "rejects",
    Throws = "throws",
  }
}

impl AssertMethod {
  /// The method's parameters as the testing module declares them, each a name and what follows it.
  fn params(self) -> &'static [(&'static str, &'static str)] {
    match self {
      AssertMethod::Ok => &[("value", ": unknown"), ("message", "?: string")],
      AssertMethod::Equal => &[("actual", ": unknown"), ("expected", ": unknown"), ("message", "?: string")],
      AssertMethod::Match => &[("actual", ": unknown"), ("pattern", ": string | RegExp"), ("message", "?: string")],
      AssertMethod::Rejects | AssertMethod::Throws => &[("run", ": Promise<unknown> | (() => Promise<unknown>)"), ("kind", "?: string")],
    }
  }

  /// Whether the method reads a run, which a test awaits.
  pub fn runs(self) -> bool {
    matches!(self, AssertMethod::Rejects | AssertMethod::Throws)
  }
}

/// The `assert` object of the testing module, one method per row.
pub fn assert_object() -> String {
  let mut out = String::from("export const assert = {\n");
  for method in AssertMethod::ALL {
    let params: Vec<String> = method.params().iter().map(|(name, rest)| format!("{name}{rest}")).collect();
    out.push_str(&format!("  {}({}): {} {{\n", method.name(), params.join(", "), if method.runs() { "Promise<void>" } else { "void" }));
    for (name, _) in method.params() {
      out.push_str(&format!("    void {name};\n"));
    }
    out.push_str(if method.runs() { "    return lowered();\n  },\n" } else { "    lowered();\n  },\n" });
  }
  out.push_str("};\n");
  out
}

named! {
  /// A type `expect.any` takes, by the name of its constructor.
  AnyOf {
    String = "String",
    Number = "Number",
    BigInt = "BigInt",
    Boolean = "Boolean",
    Array = "Array",
    Object = "Object",
    Date = "Date",
    Map = "Map",
    Set = "Set",
    Error = "Error",
    RegExp = "RegExp",
  }
}

impl AnyOf {
  /// Whether `value` is what the constructor makes, as the value model holds it. An integer is both a `Number` and a `BigInt`, since the model does not tell them apart. `Object` is what `typeof` calls an object, `null` among them.
  pub fn holds(self, value: &Value) -> bool {
    match self {
      AnyOf::String => matches!(value, Value::Str(_)),
      AnyOf::Number => matches!(value, Value::Int(_) | Value::UInt(_) | Value::F32(_) | Value::F64(_)),
      AnyOf::BigInt => matches!(value, Value::Int(_) | Value::UInt(_)),
      AnyOf::Boolean => matches!(value, Value::Bool(_)),
      AnyOf::Array => matches!(value, Value::Seq(items) if items.kind() == Collection::Plain),
      AnyOf::Object => matches!(value, Value::Map(_) | Value::Seq(_) | Value::Null) || AnyOf::Date.holds(value),
      AnyOf::Date => matches!(value, Value::Variant { tag, .. } if tag == typed::DATE),
      AnyOf::Map => matches!(value, Value::Map(map) if map.kind() == Collection::Map),
      AnyOf::Set => matches!(value, Value::Seq(items) if items.kind() == Collection::Set),
      AnyOf::Error => matches!(value, Value::Map(map) if map.kind() == Collection::Error),
      AnyOf::RegExp => matches!(value, Value::Map(map) if map.get(typed::REGEX).is_some()),
    }
  }
}

/// The types `expect.any` takes as a sentence lists them.
pub fn any_types() -> String {
  listed(&AnyOf::ALL.iter().map(|of| of.name()).collect::<Vec<_>>(), "and")
}

/// The type of what `expect.any` takes, as the testing module declares it: the constructor of every row.
pub fn any_of_type() -> String {
  AnyOf::ALL.iter().map(|of| format!("{}Constructor", of.name())).collect::<Vec<_>>().join(" | ")
}

named! {
  /// A helper of `expect` that stands for a kind of value inside an expected one: `expect.any(String)`.
  ExpectHelper {
    Any = "any",
    Anything = "anything",
    ObjectContaining = "objectContaining",
    ArrayContaining = "arrayContaining",
    StringContaining = "stringContaining",
    StringMatching = "stringMatching",
    CloseTo = "closeTo",
  }
}

impl ExpectHelper {
  /// Whether `expect.not` has the helper too, for a value that does not hold or match what it names.
  pub fn negated(self) -> bool {
    match self {
      ExpectHelper::ObjectContaining | ExpectHelper::ArrayContaining | ExpectHelper::StringContaining | ExpectHelper::StringMatching => true,
      ExpectHelper::Any | ExpectHelper::Anything | ExpectHelper::CloseTo => false,
    }
  }

  /// The helper's parameters as the `Expect` interface declares them.
  fn params(self) -> String {
    match self {
      ExpectHelper::Any => format!("type: {}", any_of_type()),
      ExpectHelper::Anything => String::new(),
      ExpectHelper::ObjectContaining => "value: object".to_owned(),
      ExpectHelper::ArrayContaining => "value: readonly unknown[]".to_owned(),
      ExpectHelper::StringContaining => "value: string".to_owned(),
      ExpectHelper::StringMatching => "value: string | RegExp".to_owned(),
      ExpectHelper::CloseTo => "value: number, digits?: number".to_owned(),
    }
  }
}

/// The helpers of the `Expect` interface, one line each, with the ones `expect.not` has under `not`.
pub fn expect_helper_members() -> String {
  let mut out: String = ExpectHelper::ALL.iter().map(|helper| format!("  {}({}): any;\n", helper.name(), helper.params())).collect();
  out.push_str("  not: {\n");
  for helper in ExpectHelper::ALL.iter().filter(|helper| helper.negated()) {
    out.push_str(&format!("    {}({}): any;\n", helper.name(), helper.params()));
  }
  out.push_str("  };\n");
  out
}

/// The helpers of `expect` as a sentence lists them.
pub fn expect_helpers() -> String {
  listed(&ExpectHelper::ALL.iter().map(|helper| helper.name()).collect::<Vec<_>>(), "and")
}

/// The helpers `expect.not` has as a sentence lists them.
pub fn negated_helpers() -> String {
  listed(&ExpectHelper::ALL.iter().filter(|helper| helper.negated()).map(|helper| helper.name()).collect::<Vec<_>>(), "and")
}

named! {
  /// A field of `c.trace`, what a body test reads back of what a body did.
  TraceField {
    Calls = "calls",
    Session = "session",
    Redirect = "redirect",
    Notice = "notice",
    Next = "next",
  }
}

impl TraceField {
  /// The field's type as the `Trace` interface declares it.
  fn ty(self) -> &'static str {
    match self {
      TraceField::Calls => "{ service: string; method: string; args: Record<string, unknown> }[]",
      TraceField::Session => "{ written: string[]; extended: number | null }",
      TraceField::Redirect | TraceField::Notice => "string | null",
      TraceField::Next => "string[]",
    }
  }

  /// The comment the `Trace` interface carries above the field, empty for a field that has none.
  fn doc(self) -> &'static str {
    match self {
      TraceField::Next => "The requests a middleware handed `next`, each as its path and query; `next` answers each with a 200 and no body.",
      TraceField::Calls | TraceField::Session | TraceField::Redirect | TraceField::Notice => "",
    }
  }
}

/// The `Trace` interface of the testing module, one member per row.
pub fn trace_interface() -> String {
  let mut out = String::from("export interface Trace {\n");
  for field in TraceField::ALL {
    if !field.doc().is_empty() {
      out.push_str(&format!("  /** {} */\n", field.doc()));
    }
    out.push_str(&format!("  {}: {};\n", field.name(), field.ty()));
  }
  out.push_str("}\n\n");
  out
}

/// The fields of `c.trace` as a sentence lists them.
pub fn trace_fields() -> String {
  listed(&TraceField::ALL.iter().map(|field| field.name()).collect::<Vec<_>>(), "and")
}

/// What a method of a mock function does to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MockAct {
  /// It answers this value from here on, or the next call alone when `once`.
  Returns { once: bool },
  /// It fails with this value.
  Fails { once: bool },
  /// It calls this function.
  Calls { once: bool },
  /// Its calls are forgotten, and its answers too when `reset`.
  Clears { reset: bool },
}

impl MockMethod {
  pub fn act(self) -> MockAct {
    match self {
      MockMethod::ReturnValue | MockMethod::ResolvedValue => MockAct::Returns { once: false },
      MockMethod::ReturnValueOnce | MockMethod::ResolvedValueOnce => MockAct::Returns { once: true },
      MockMethod::RejectedValue => MockAct::Fails { once: false },
      MockMethod::RejectedValueOnce => MockAct::Fails { once: true },
      MockMethod::Implementation => MockAct::Calls { once: false },
      MockMethod::ImplementationOnce => MockAct::Calls { once: true },
      MockMethod::Clear => MockAct::Clears { reset: false },
      MockMethod::Reset | MockMethod::Restore => MockAct::Clears { reset: true },
    }
  }

  /// The method's parameters as the `MockFunction` interface declares them.
  fn params(self) -> &'static str {
    match self.act() {
      MockAct::Returns { .. } => "value: unknown",
      MockAct::Fails { .. } => "error: unknown",
      MockAct::Calls { .. } => "impl: (...args: A) => R",
      MockAct::Clears { .. } => "",
    }
  }
}

/// The methods of the `MockFunction` interface, one line each.
pub fn mock_function_members() -> String {
  MockMethod::ALL.iter().map(|method| format!("  {}({}): this;\n", method.name(), method.params())).collect()
}

/// The `Modified` type of the testing module: a `test` or a `describe` of type `F` with `each` of type `R`, what `T` adds and every modifier, each answering the same again.
pub fn modified_type() -> String {
  let names: Vec<String> = Modifier::ALL.iter().map(|modifier| format!("\"{}\"", modifier.name())).collect();
  format!("type Modified<F, R, T = {{}}> = F & T & {{ each: R }} & {{ [M in {}]: Modified<F, R, T> }};\n", names.join(" | "))
}
