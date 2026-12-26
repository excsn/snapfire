//! The locales Next's Pages Router is configured with, `i18n` in `next.config`, written as `[locales]`. Next and FSR route them alike: a locale is the path's first segment and the default locale has none.

use oxc_allocator::Allocator;
use oxc_ast::ast::{self as js, Expression};
use oxc_ast_visit::{walk, Visit};
use oxc_span::{GetSpan, Span};

use crate::syntax::{key_name, key_value, lossy, parse};
use crate::{Pass, Report, Tree};

pub(crate) struct NextLocales;

/// What the first `i18n` object with locales in a file says.
struct I18n {
  locales: Vec<String>,
  default: Option<String>,
  /// Whether Next picks a locale from the cookie and `Accept-Language`, which `localeDetection: false` turns off.
  detects: bool,
  domains: Option<Span>,
}

impl<'a> Visit<'a> for I18n {
  fn visit_object_property(&mut self, property: &js::ObjectProperty<'a>) {
    if let (true, Some("i18n"), Expression::ObjectExpression(held)) = (self.locales.is_empty(), key_name(&property.key), &property.value) {
      for setting in &held.properties {
        match key_value(setting) {
          Some(("locales", Expression::ArrayExpression(list))) => {
            self.locales = list.elements.iter().filter_map(|item| match item.as_expression() {
              Some(Expression::StringLiteral(tag)) => Some(lossy(tag.value)),
              _ => None,
            }).collect();
          }
          Some(("defaultLocale", Expression::StringLiteral(tag))) => self.default = Some(lossy(tag.value)),
          Some(("localeDetection", Expression::BooleanLiteral(flag))) => self.detects = flag.value,
          Some(("domains", value)) => self.domains = Some(value.span()),
          _ => {}
        }
      }
    }
    walk::walk_object_property(self, property);
  }
}

impl Pass for NextLocales {
  fn name(&self) -> &'static str {
    "next-locales"
  }

  fn run(&self, tree: &mut Tree, report: &mut Report) {
    if report.config.iter().any(|table| table.starts_with("[locales]")) {
      return;
    }
    let configs: Vec<String> = tree.paths().filter(|path| path.starts_with("next.config.") || path.starts_with("next-i18next.config.")).map(str::to_owned).collect();
    for path in configs {
      let Some(text) = tree.text(&path).map(str::to_owned) else { continue };
      let allocator = Allocator::default();
      let Ok(parsed) = parse(&allocator, &path, &text) else { continue };
      let mut i18n = I18n { locales: Vec::new(), default: None, detects: true, domains: None };
      i18n.visit_program(&parsed.program);
      let Some(first) = i18n.locales.first() else { continue };
      let default = i18n.default.as_ref().filter(|named| i18n.locales.contains(named)).unwrap_or(first);
      let supported: Vec<String> = i18n.locales.iter().map(|tag| format!("\"{tag}\"")).collect();
      let mut table = format!("[locales]\nsupported = [{}]\ndefault = \"{default}\"\n", supported.join(", "));
      if !i18n.detects {
        table.push_str("order = [\"prefix\"]\n");
      }
      report.config.push(table);
      if let Some(domains) = i18n.domains {
        report.note(&path, parsed.line(domains), "`domains` gives a locale a domain of its own, which `[locales]` has no counterpart for: a locale is the path's first segment and the default locale has none");
      }
      return;
    }
  }
}
