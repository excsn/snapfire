//! The tables of the names a body test writes: each name finds its own row and the declarations written from the rows carry every one.

use snapfire_fsr_core::context::listed;
use snapfire_fsr_core::testing::{any_of_type, assert_object, mock_function_members, modified_type, AnyOf, AssertMethod, MockAct, MockMethod, Modifier};
use snapfire_fsr_core::value::typed;
use snapfire_fsr_core::{Collection, Value, ValueMap, ValueSeq};

#[test]
fn every_modifier_and_mock_method_is_found_by_its_name() {
  for modifier in Modifier::ALL {
    assert_eq!(Modifier::from_name(modifier.name()), Some(*modifier));
  }
  for method in MockMethod::ALL {
    assert_eq!(MockMethod::from_name(method.name()), Some(*method));
  }
  for other in ["each", "todo", "fails", "mockName", ""] {
    assert_eq!((Modifier::from_name(other), MockMethod::from_name(other)), (None, None), "{other}");
  }
}

#[test]
fn the_declarations_carry_every_row() {
  let modified = modified_type();
  for modifier in Modifier::ALL {
    assert_eq!(modified.matches(&format!("\"{}\"", modifier.name())).count(), 1, "{modified}");
  }
  let members = mock_function_members();
  assert_eq!(members.lines().count(), MockMethod::ALL.len());
  assert!(members.contains("  mockRestore(): this;\n"), "{members}");
  assert!(members.contains("  mockImplementationOnce(impl: (...args: A) => R): this;\n"), "{members}");
}

#[test]
fn a_once_method_answers_the_next_call_alone_and_restore_resets() {
  assert_eq!(MockMethod::ResolvedValueOnce.act(), MockAct::Returns { once: true });
  assert_eq!(MockMethod::RejectedValue.act(), MockAct::Fails { once: false });
  assert_eq!(MockMethod::Restore.act(), MockAct::Clears { reset: true });
  assert_eq!(MockMethod::Clear.act(), MockAct::Clears { reset: false });
}

#[test]
fn the_assert_object_declares_a_method_for_every_row() {
  let declared = assert_object();
  for method in AssertMethod::ALL {
    assert_eq!(declared.matches(&format!("\n  {}(", method.name())).count(), 1, "{declared}");
  }
  assert!(declared.contains("  throws(run: Promise<unknown> | (() => Promise<unknown>), kind?: string): Promise<void> {\n    void run;\n    void kind;\n    return lowered();\n  },\n"), "{declared}");
  assert_eq!(listed(&["ok", "equal", "match"], "and"), "`ok`, `equal` and `match`");
  assert_eq!(listed(&["ok"], "or"), "`ok`");
}

#[test]
fn each_type_expect_any_takes_holds_what_its_constructor_makes_and_nothing_else() {
  let date = Value::Variant { tag: typed::DATE.to_owned(), payload: Some(Box::new(Value::Int(0))) };
  let map = Value::Map(ValueMap::default().with_kind(Collection::Map));
  let set = Value::Seq(ValueSeq::default().with_kind(Collection::Set));
  let error = Value::Map(ValueMap::default().with_kind(Collection::Error));
  let list = Value::Seq(ValueSeq::default());
  let record = Value::Map(ValueMap::default());
  let rows: [(AnyOf, &[&Value]); 6] = [(AnyOf::Date, &[&date]), (AnyOf::Map, &[&map]), (AnyOf::Set, &[&set]), (AnyOf::Error, &[&error]), (AnyOf::Array, &[&list]), (AnyOf::Object, &[&date, &map, &set, &error, &list, &record, &Value::Null])];
  for (of, held) in rows {
    for value in [&date, &map, &set, &error, &list, &record, &Value::Null, &Value::Bool(true)] {
      assert_eq!(of.holds(value), held.iter().any(|h| std::ptr::eq(*h, value)), "{of:?} {value:?}");
    }
  }
  assert!(AnyOf::Number.holds(&Value::Int(1)) && AnyOf::BigInt.holds(&Value::Int(1)) && AnyOf::Number.holds(&Value::F64(1.5)) && !AnyOf::BigInt.holds(&Value::F64(1.5)));
  assert_eq!(any_of_type().split(" | ").count(), AnyOf::ALL.len());
  assert!(any_of_type().starts_with("StringConstructor | NumberConstructor | "), "{}", any_of_type());
}

#[test]
fn a_declaration_says_what_it_makes_and_how_it_asks_to_run() {
  use snapfire_fsr_core::testing::{declarations, Asks, Declaration, Declares};
  for declaration in Declaration::ALL {
    assert_eq!(Declaration::from_name(declaration.name()), Some(*declaration));
  }
  assert_eq!((Declaration::Xtest.declares(), Declaration::Xtest.asks()), (Declares::Test, Asks::Skip));
  assert_eq!((Declaration::Fdescribe.declares(), Declaration::Fdescribe.asks()), (Declares::Group, Asks::Only));
  assert_eq!((Declaration::AfterEach.declares(), Declaration::AfterEach.asks()), (Declares::Hook { before: false, all: false }, Asks::Run));
  assert_eq!(Declaration::BeforeAll.declares(), Declares::Hook { before: true, all: true });
  assert!(declarations("or").ends_with("`beforeEach` or `afterEach`"), "{}", declarations("or"));
}

#[test]
fn expect_not_has_the_containing_and_matching_helpers_alone() {
  use snapfire_fsr_core::testing::{expect_helper_members, negated_helpers, ExpectHelper};
  for helper in ExpectHelper::ALL {
    assert_eq!(ExpectHelper::from_name(helper.name()), Some(*helper));
  }
  let negated: Vec<&str> = ExpectHelper::ALL.iter().filter(|helper| helper.negated()).map(|helper| helper.name()).collect();
  assert_eq!(negated, ["objectContaining", "arrayContaining", "stringContaining", "stringMatching"]);
  assert_eq!(negated_helpers(), "`objectContaining`, `arrayContaining`, `stringContaining` and `stringMatching`");
  let members = expect_helper_members();
  assert_eq!(members.matches("    ").count(), negated.len());
  assert!(members.contains("  closeTo(value: number, digits?: number): any;\n  not: {\n    objectContaining(value: object): any;\n"), "{members}");
}

#[test]
fn the_trace_interface_declares_a_member_for_every_field() {
  use snapfire_fsr_core::testing::{trace_fields, trace_interface, TraceField};
  let declared = trace_interface();
  for field in TraceField::ALL {
    assert_eq!(TraceField::from_name(field.name()), Some(*field));
    assert_eq!(declared.matches(&format!("\n  {}: ", field.name())).count(), 1, "{declared}");
  }
  assert_eq!(trace_fields(), "`calls`, `session`, `redirect`, `notice`, `next`, `headers` and `cookies`");
}

/// DEFECTS 1.384.
#[test]
fn a_body_tests_mock_is_written_from_the_table_as_it_was_typed_by_hand() {
  use snapfire_fsr_core::testing::{mock_fields, mock_interface, Dialect, MockField};
  let request = snapfire_fsr_core::context::mock_request_type();
  let expected = format!("export interface Mock<Input = void> {{\n  session?: Partial<Session>;\n  host?: string;\n  /** `ctx.path`; empty when absent. */\n  path?: string;\n  /** `ctx.locale`; `en` when absent. */\n  locale?: string;\n  /** `ctx.origin`; null when absent. */\n  origin?: string;\n  config?: Partial<Config>;\n  services?: Mocked<Services>;\n  input?: Input;\n  /** The line a middleware reads as `request`. A field left out reads as it does for a request with no query, no site and no header. */\n  request?: {request};\n  params?: Record<string, string>;\n  query?: Record<string, string>;\n  identity?: {{ subject: string; claims?: Record<string, unknown> }};\n  /** `ctx.locales`; the one locale the test runs under when absent. */\n  locales?: string[];\n  /** The headers the request came with, which a body reads as `headers`. */\n  headers?: Record<string, string>;\n  /** The cookies the request came with, each by its name, which a body reads as `cookies`. */\n  cookies?: Record<string, string>;\n}}\n");
  assert_eq!(mock_interface(Dialect::Body), expected);
  let spec: Vec<&str> = mock_fields(Dialect::Spec).into_iter().map(MockField::name).collect();
  assert_eq!(spec, ["session", "host", "path", "locale", "services", "native", "input", "params", "query", "identity"]);
}
