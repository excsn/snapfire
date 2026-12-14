// Ported from oxlint (crates/oxc_linter/src/rules/unicorn/no_unreadable_array_destructuring.rs) at oxc crates_v0.155.0, MIT License, Copyright (c) 2024-present VoidZero Inc. & Contributors.

use oxc_ast::{
    AstKind,
    ast::{ArrayAssignmentTargetElement, ArrayPatternElement},
};
use oxc_diagnostics::OxcDiagnostic;
use crate::js::declare_rule;
use oxc_span::Span;

use crate::js::{AstNode, context::LintContext, rule::Rule};

fn no_unreadable_array_destructuring_diagnostic(span: Span) -> OxcDiagnostic {
    OxcDiagnostic::warn("Array destructuring may not contain consecutive ignored values.")
        .with_label(span)
}

#[derive(Debug, Default, Clone)]
pub struct NoUnreadableArrayDestructuring;

declare_rule!(
    /// ### What it does
    ///
    /// Disallows destructuring values from an array in ways that are difficult to read.
    ///
    /// ### Why is this bad?
    ///
    /// Destructuring can be very useful, but it can also make some code harder to read.
    /// This rule prevents ignoring consecutive values (e.g. `let [,,foo] = array`)
    /// when destructuring from an array.
    ///
    /// ### Examples
    ///
    /// Examples of **incorrect** code for this rule:
    /// ```javascript
    /// const [,, foo] = parts;
    /// const [,,...rest] = parts;
    /// ```
    ///
    /// Examples of **correct** code for this rule:
    /// ```javascript
    /// const [foo] = parts;
    /// const foo = parts[3];
    /// const rest = parts.slice(2);
    ///
    /// // One is fine
    /// const [, foo] = parts;
    /// ```
    NoUnreadableArrayDestructuring,
    "unicorn",
    "no-unreadable-array-destructuring",
    Style,
    recommended = true,
    fix = RuleFixMeta::FixPending,
);

fn is_unreadable_array_destructuring<T>(elements: &[T], is_hole: impl Fn(&T) -> bool, has_rest: bool) -> bool {
    if elements.len() >= 3 && elements.windows(2).any(|window| window.iter().all(&is_hole)) {
        return true;
    }

    if elements.len() == 2 && elements.iter().all(&is_hole) && has_rest {
        return true;
    }

    false
}

impl Rule for NoUnreadableArrayDestructuring {
    fn run<'a>(&self, node: &AstNode<'a>, ctx: &LintContext<'a>) {
        match node.kind() {
            AstKind::ArrayPattern(array_pattern)
                if is_unreadable_array_destructuring(
                    &array_pattern.elements,
                    ArrayPatternElement::is_elision,
                    array_pattern.rest.is_some(),
                ) =>
            {
                ctx.diagnostic(no_unreadable_array_destructuring_diagnostic(array_pattern.span));
            }
            AstKind::ArrayAssignmentTarget(array_pattern)
                if is_unreadable_array_destructuring(
                    &array_pattern.elements,
                    ArrayAssignmentTargetElement::is_elision,
                    array_pattern.rest.is_some(),
                ) =>
            {
                ctx.diagnostic(no_unreadable_array_destructuring_diagnostic(array_pattern.span));
            }
            _ => {}
        }
    }
}

#[test]
fn test() {
    use crate::js::tester::Tester;

    let pass = vec![
        "const [, foo] = parts;",
        "const [foo] = parts;",
        "const [foo,,bar] = parts;",
        "const [foo,   ,     bar] = parts;",
        "const [foo,] = parts;",
        "const [foo,,] = parts;",
        "const [foo,, bar,, baz] = parts;",
        "[,foo] = bar;",
        "({parts: [,foo]} = bar);",
        "function foo([, bar]) {}",
        "function foo([bar]) {}",
        "function foo([bar,,baz]) {}",
        "function foo([bar,   ,     baz]) {}",
        "function foo([bar,]) {}",
        "function foo([bar,,]) {}",
        "function foo([bar,, baz,, qux]) {}",
        "const [, ...rest] = parts;",
        // This is stupid, but valid code
        "const [,,] = parts;",
    ];

    let fail = vec![
        "const [,, foo] = parts;",
        "const [foo,,, bar] = parts;",
        "const [foo,,,] = parts;",
        "const [foo, bar,, baz ,,, qux] = parts;",
        "[,, foo] = bar;",
        "({parts: [,, foo]} = bar);",
        "function foo([,, bar]) {}",
        "function foo([bar,,, baz]) {}",
        "function foo([bar,,,]) {}",
        "function foo([bar, baz,, qux ,,, quux]) {}",
        "const [,,...rest] = parts;",
        // This is stupid, but valid code
        "const [,,,] = parts;",
        // Should add parentheses to array
        "const [,,...rest] = new Array;",
        "const [,,...rest] = (0, foo);",
        "let [,,thirdElement] = new Array;",
        "var [,,thirdElement] = (((0, foo)));",
        "let [,,[,,thirdElementInThirdElement]] = foo",
        // Variable is not `Identifier`
        "let [,,{propertyOfThirdElement}] = foo",
        // Multiple declarations
        "let [,,thirdElement] = foo, anotherVariable = bar;",
        // Default value
        "let [,,thirdElement = {}] = foo;",
        "for (const [, , id] of shuffle(list)) {}",
        // Space after keyword
        "let[,,thirdElement] = foo;",
        "let[,,...thirdElement] = foo;",
        "const[,,thirdElement] = foo;",
        "const[,,...thirdElement] = foo;",
        "var[,,thirdElement] = foo;",
        "var[,,...thirdElement] = foo;",
        "let[]=[],[,,thirdElement] = foo;",
    ];

    Tester::new(
        NoUnreadableArrayDestructuring::NAME,
        NoUnreadableArrayDestructuring::PLUGIN,
        pass,
        fail,
    )
    .test();
}
