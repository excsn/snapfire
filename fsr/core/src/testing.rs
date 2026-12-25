//! The names a body test writes, each in one table: what `fsr test` takes is read from it and the testing module declares it from the same rows.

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

/// `names` as a sentence lists them: `` `a`, `b` and `c` ``.
pub fn listed(names: &[&str]) -> String {
  match names {
    [] => String::new(),
    [only] => format!("`{only}`"),
    [rest @ .., last] => format!("{} and `{last}`", rest.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")),
  }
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
