//! The tables of the names a body test writes: each name finds its own row and the declarations written from the rows carry every one.

use snapfire_fsr_core::testing::{assert_object, listed, mock_function_members, modified_type, AssertMethod, MockAct, MockMethod, Modifier};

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
  assert_eq!(listed(&["ok", "equal", "match"]), "`ok`, `equal` and `match`");
  assert_eq!(listed(&["ok"]), "`ok`");
}
