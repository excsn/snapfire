use crate::*;

/// The fields ECMA-402's `ToDateTimeOptions` adds when the options name none, by the method that formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Defaults {
  /// `Intl.DateTimeFormat`'s `format`: a year, a month and a day when no date or time field is named.
  Format,
  /// `toLocaleDateString`: a year, a month and a day when no date field is named.
  Date,
  /// `toLocaleTimeString`: an hour, a minute and a second when no time field is named.
  Time,
  /// `toLocaleString`: all six when no date or time field is named.
  All,
}

impl<'a> Lowerer<'a> {
  /// Leaves an `Intl.Segmenter` on a web render path to the browser, which splits by its own Unicode tables. A body and a terminal page split by ICU's.
  pub(crate) fn grapheme_segmenter(&mut self, made: &js::NewExpression) -> Lowered<()> {
    if !self.reaches(Reach::Terminal) && self.on_render_path() {
      return Err(self.browser_only(made.span, "`Intl.Segmenter` on a render path, which splits by the browser's own Unicode tables"));
    }
    Ok(())
  }

  /// Whether `made` splits into graphemes, its granularity unset or `"grapheme"`.
  pub(crate) fn splits_graphemes(&self, made: &js::NewExpression) -> bool {
    let granularity = made.arguments.get(1).map(|options| match crate::syntax::arg_expr(options) {
      js::Expression::ObjectExpression(obj) => obj.properties.iter().find_map(|prop| match prop {
        js::ObjectPropertyKind::ObjectProperty(prop) => match crate::syntax::prop_of(prop) {
          crate::syntax::Prop::KeyValue(kv) if prop_name(&kv.key, kv.key.is_computed()).as_deref() == Some("granularity") => Some(match &kv.value {
            js::Expression::StringLiteral(s) => crate::lossy(s.value),
            _ => String::new(),
          }),
          _ => None,
        },
        _ => None,
      }),
      _ => Some(String::new()),
    });
    matches!(granularity.flatten().as_deref(), None | Some("grapheme"))
  }

  /// `lower` of `inputs`, on a web render path bound to names first and its value a `Replay` of the call the browser's copy makes: `form`, such as `NumberFormat#format`, the locales and options `made` writes and the inputs. Anywhere else `lower` of `inputs` as they are.
  pub(crate) fn replayed(&mut self, form: &str, made: &[js::Argument], inputs: Vec<Expr>, lower: impl FnOnce(&mut Self, Vec<Expr>) -> Lowered<Expr>) -> Lowered<Expr> {
    if self.reaches(Reach::Terminal) || !self.on_render_path() {
      return lower(self, inputs);
    }
    let names: Vec<String> = inputs.iter().map(|_| self.temp()).collect();
    let written = |i: usize| made.get(i).map(|a| strip_parens(crate::syntax::arg_expr(a))).filter(|e| !matches!(e, js::Expression::Identifier(id) if id.name.as_str() == "undefined"));
    let locales = match written(0) {
      None => Expr::Ext { module: "intl".to_owned(), name: "localeTag".to_owned(), args: Vec::new() },
      Some(e) => self.expr(e)?,
    };
    let options = match written(1) {
      None => Expr::Lit(Lit::Null),
      Some(e) => self.expr(e)?,
    };
    let mut call = vec![Entry::Item(Expr::lit_str(form)), Entry::Item(locales), Entry::Item(options)];
    call.extend(names.iter().map(|name| Entry::Item(Expr::Var(name.clone()))));
    let value = lower(self, names.iter().map(|name| Expr::Var(name.clone())).collect())?;
    let mut block: Vec<Stmt> = names.into_iter().zip(inputs).map(|(name, expr)| Stmt::Let { name, expr }).collect();
    block.push(Stmt::Return(Expr::Builtin { name: Builtin::Replay, args: vec![Expr::Array(call), value] }));
    Ok(Expr::Block(block))
  }

  /// `collator.compare` as a value, a function of two strings, when `collator` is an `Intl.Collator`.
  pub(crate) fn collator_compare(&mut self, member: &js::MemberExpression) -> Lowered<Option<Expr>> {
    if !matches!(crate::syntax::prop(member), crate::syntax::MemberProp::Ident(p) if p.name.as_str() == "compare") {
      return Ok(None);
    }
    let Some(made) = self.formatter_of(member.object()).filter(|made| platform_object(made) == Some("Collator")) else { return Ok(None) };
    let (a, b) = (self.temp(), self.temp());
    let body = self.replayed("Collator#compare", &made.arguments, vec![Expr::Var(a.clone()), Expr::Var(b.clone())], |me, values| me.intl_call("Collator", &made.arguments, values, made.span))?;
    Ok(Some(Expr::Lambda { params: vec![a, b], body: Box::new(body) }))
  }

  /// A formatter's call as the `intl` member that answers it the same way under the locale written where it is made, else the request's: `format` of `Intl.NumberFormat`, `Intl.DateTimeFormat`, `Intl.ListFormat` and `Intl.RelativeTimeFormat`, `select` of `Intl.PluralRules` and `compare` of `Intl.Collator`.
  pub(crate) fn intl_call(&mut self, formatter: &str, made: &[js::Argument], mut values: Vec<Expr>, span: Span) -> Lowered<Expr> {
    let wants = match formatter {
      "Collator" | "RelativeTimeFormat" => 2,
      _ => 1,
    };
    if values.len() < wants {
      return Err(self.residue(span, format!("`Intl.{formatter}` called with {} of its {wants} arguments", values.len())));
    }
    values.truncate(wants);
    if matches!(formatter, "NumberFormat" | "DateTimeFormat" | "ListFormat") {
      return self.intl_format(formatter, made, values.remove(0), span);
    }
    let (locale, options) = self.intl_made(formatter, made)?;
    let (name, allowed): (&str, &[(&str, &[&str])]) = match formatter {
      "PluralRules" => ("plural", &[("type", &["cardinal", "ordinal"])]),
      "Collator" => ("compare", &[("sensitivity", &["base", "accent", "case", "variant"]), ("numeric", &[]), ("usage", &["sort"]), ("ignorePunctuation", &[]), ("caseFirst", &["upper", "lower", "false"])]),
      "DurationFormat" => ("duration", &[("style", &["long", "short", "narrow", "digital"])]),
      "DisplayNames" => ("displayNames", &[("type", &["language", "region", "script", "currency", "calendar", "dateTimeField"]), ("style", &["long", "short", "narrow"]), ("languageDisplay", &["dialect", "standard"]), ("fallback", &["code", "none"])]),
      _ => ("relative", &[("numeric", &["always", "auto"]), ("style", &["long", "short", "narrow"])]),
    };
    let mut entries: Vec<Entry> = locale.into_iter().collect();
    entries.extend(self.intl_options(formatter, &options, allowed, span)?);
    values.push(Expr::Object(entries));
    Ok(Expr::Ext { module: "intl".to_owned(), name: name.to_owned(), args: values })
  }

  /// The locale and the options a formatter is made with: the locale `None` for the request's.
  pub(crate) fn intl_made<'m>(&mut self, formatter: &str, made: &'m [js::Argument<'m>]) -> Lowered<(Option<Entry>, Vec<(String, &'m js::Expression<'m>)>)> {
    let locale = match made.first().map(|a| strip_parens(crate::syntax::arg_expr(a))) {
      None => None,
      Some(js::Expression::Identifier(id)) if id.name.as_str() == "undefined" => None,
      Some(js::Expression::StringLiteral(s)) => Some(Expr::lit_str(crate::lossy(s.value))),
      Some(other) => Some(self.expr(other)?),
    };
    let mut options: Vec<(String, &'m js::Expression<'m>)> = Vec::new();
    if let Some(given) = made.get(1) {
      let js::Expression::ObjectExpression(obj) = crate::syntax::arg_expr(given) else { return Err(self.residue(crate::syntax::arg_expr(given).span(), format!("`Intl.{formatter}` options that are not an object literal"))) };
      for prop in &obj.properties {
        let js::ObjectPropertyKind::ObjectProperty(prop) = prop else { return Err(self.residue(obj.span, format!("a spread in `Intl.{formatter}` options"))) };
        let crate::syntax::Prop::KeyValue(kv) = crate::syntax::prop_of(prop) else { return Err(self.residue(obj.span, format!("an `Intl.{formatter}` option written other than `key: value`"))) };
        let key = prop_name(&kv.key, kv.key.is_computed()).ok_or_else(|| self.residue(kv.key.span(), format!("a computed `Intl.{formatter}` option")))?;
        options.push((key, &kv.value));
      }
    }
    Ok((locale.map(|tag| Entry::Field("locale".to_owned(), tag)), options))
  }

  /// `options` as entries, each key one `allowed` names; a string written in place must be one of the key's values when it lists any.
  pub(crate) fn intl_options(&mut self, formatter: &str, options: &[(String, &js::Expression)], allowed: &[(&str, &[&str])], span: Span) -> Lowered<Vec<Entry>> {
    let mut entries = Vec::new();
    for (key, v) in options {
      let Some((_, values)) = allowed.iter().find(|(k, _)| k == key) else {
        let read = allowed.iter().map(|(k, _)| format!("`{k}`")).collect::<Vec<_>>();
        return Err(self.residue(span, format!("the `Intl.{formatter}` option `{key}`; {} are read", list_and(&read))));
      };
      if let js::Expression::StringLiteral(s) = v {
        let text = crate::lossy(s.value);
        if !values.is_empty() && !values.contains(&text.as_str()) {
          let read = values.iter().map(|v| format!("`\"{v}\"`")).collect::<Vec<_>>();
          return Err(self.residue(v.span(), format!("`{key}: \"{text}\"` in `Intl.{formatter}`; {} are read", list_and(&read))));
        }
      }
      entries.push(Entry::Field(key.clone(), self.expr(v)?));
    }
    Ok(entries)
  }

  /// The instant `value` moved by the offset of the zone `name`, which written as UTC reads as the time in that zone.
  fn shifted_into(&mut self, value: Expr, name: &str) -> Expr {
    let at = self.temp();
    let offset = Expr::Ext { module: "time".to_owned(), name: "offsetIn".to_owned(), args: vec![Expr::Var(at.clone()), Expr::lit_str(name)] };
    let shifted = Expr::Arith(ArithOp::Sub, Box::new(Expr::Var(at.clone())), Box::new(Expr::Arith(ArithOp::Mul, Box::new(offset), Box::new(Expr::Lit(Lit::Float(60_000.0))))));
    Expr::Block(vec![Stmt::Let { name: at, expr: Expr::Num(Box::new(value)) }, Stmt::Return(shifted)])
  }

  /// `toLocaleString(locale, { timeZone })` and `toLocaleTimeString(locale, { timeZone })` of a date in the zone the options name: the numeric date and the time. For `mode` `"time"` it is the time alone. `None` when the options name anything but a `timeZone` written in place.
  pub(crate) fn date_in_zone(&mut self, made: &[js::Argument], value: Expr, mode: &str) -> Lowered<Option<Expr>> {
    let Some(js::Expression::ObjectExpression(obj)) = made.get(1).map(|a| strip_parens(crate::syntax::arg_expr(a))) else { return Ok(None) };
    let [js::ObjectPropertyKind::ObjectProperty(prop)] = &obj.properties[..] else { return Ok(None) };
    let crate::syntax::Prop::KeyValue(kv) = crate::syntax::prop_of(prop) else { return Ok(None) };
    let (Some("timeZone"), js::Expression::StringLiteral(zone)) = (prop_name(&kv.key, kv.key.is_computed()).as_deref(), &kv.value) else { return Ok(None) };
    let (locale, _) = self.intl_made("DateTimeFormat", &made[..1])?;
    Ok(Some(self.numeric_in_zone(value, &crate::lossy(zone.value), locale, mode)))
  }

  /// `intl.numeric` of `value` in the zone `zone`, `UTC` or an IANA name.
  fn numeric_in_zone(&mut self, value: Expr, zone: &str, locale: Option<Entry>, mode: &str) -> Expr {
    let value = if zone == "UTC" { value } else { self.shifted_into(value, zone) };
    let tag = match locale {
      Some(Entry::Field(_, tag)) => tag,
      _ => Expr::Lit(Lit::Null),
    };
    Expr::Ext { module: "intl".to_owned(), name: "numeric".to_owned(), args: vec![value, tag, Expr::lit_str(mode)] }
  }

  /// `new Intl.NumberFormat(locale, options).format(value)`, `new Intl.DateTimeFormat(locale, options).format(value)` and `new Intl.ListFormat(locale, options).format(items)`.
  pub(crate) fn intl_format(&mut self, formatter: &str, made: &[js::Argument], value: Expr, span: Span) -> Lowered<Expr> {
    let (locale_entry, options) = self.intl_made(formatter, made)?;
    let literal = |options: &[(String, &js::Expression)], key: &str| options.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
      js::Expression::StringLiteral(s) => Some(crate::lossy(s.value)),
      _ => None,
    });
    match formatter {
      "NumberFormat" => {
        let mut entries: Vec<Entry> = locale_entry.into_iter().collect();
        if literal(&options, "style").as_deref() == Some("currency") {
          let Some((_, code)) = options.iter().find(|(k, _)| k == "currency") else { return Err(self.residue(span, "a currency style with no `currency`")) };
          let code = self.expr(code)?;
          // The browser's default display is the symbol.
          let display = match literal(&options, "currencyDisplay").as_deref() {
            None | Some("symbol") => "symbol",
            Some("code") => "code",
            Some("narrowSymbol") => "narrowSymbol",
            Some(other) => return Err(self.residue(span, format!("`currencyDisplay: \"{other}\"`; code, symbol and narrowSymbol are read"))),
          };
          entries.push(Entry::Field("display".to_owned(), Expr::lit_str(display)));
          for (key, v) in &options {
            match key.as_str() {
              "style" | "currency" | "currencyDisplay" => {}
              "minimumFractionDigits" | "maximumFractionDigits" => entries.push(Entry::Field(key.clone(), self.expr(v)?)),
              other => return Err(self.residue(span, format!("the `Intl.NumberFormat` option `{other}` with a currency; `minimumFractionDigits` and `maximumFractionDigits` are read"))),
            }
          }
          return Ok(Expr::Ext { module: "intl".to_owned(), name: "currency".to_owned(), args: vec![value, code, Expr::Object(entries)] });
        }
        let allowed: &[(&str, &[&str])] = &[
          ("style", &["decimal", "percent"]),
          ("minimumFractionDigits", &[]),
          ("maximumFractionDigits", &[]),
          ("minimumIntegerDigits", &[]),
          ("useGrouping", &["auto", "always", "min2"]),
          ("signDisplay", &["auto", "always", "exceptZero", "negative", "never"]),
        ];
        entries.extend(self.intl_options("NumberFormat", &options, allowed, span)?);
        Ok(Expr::Ext { module: "intl".to_owned(), name: "number".to_owned(), args: vec![value, Expr::Object(entries)] })
      }
      "ListFormat" => {
        let mut entries: Vec<Entry> = locale_entry.into_iter().collect();
        entries.extend(self.intl_options("ListFormat", &options, &[("type", &["conjunction", "disjunction", "unit"]), ("style", &["long", "short", "narrow"])], span)?);
        Ok(Expr::Ext { module: "intl".to_owned(), name: "list".to_owned(), args: vec![value, Expr::Object(entries)] })
      }
      _ => self.date_format(made, value, span, Defaults::Format),
    }
  }

  /// `new Intl.DateTimeFormat(locale, options).format(value)` and `toLocaleDateString`, `toLocaleTimeString` and `toLocaleString` of a date under `defaults`, the fields ECMA-402's `ToDateTimeOptions` adds when the options name none. A `timeZone` written in place, `UTC` or an IANA zone, is passed on for the server to read the instant in. A time of day without one is the viewer's, which the browser fills in; a body reads it in this machine's zone.
  pub(crate) fn date_format(&mut self, made: &[js::Argument], value: Expr, span: Span, defaults: Defaults) -> Lowered<Expr> {
    const DATE_FIELDS: [&str; 5] = ["weekday", "era", "year", "month", "day"];
    const TIME_FIELDS: [&str; 6] = ["dayPeriod", "hour", "minute", "second", "fractionalSecondDigits", "timeZoneName"];
    let (locale_entry, options) = self.intl_made("DateTimeFormat", made)?;
    if let [(key, js::Expression::StringLiteral(zone))] = &options[..] {
      if key == "timeZone" && matches!(defaults, Defaults::Format | Defaults::Date) {
        return Ok(self.numeric_in_zone(value, &crate::lossy(zone.value), locale_entry, "date"));
      }
    }
    let zone = match options.iter().find(|(k, _)| k == "timeZone") {
      Some((_, js::Expression::StringLiteral(zone))) => Some(crate::lossy(zone.value)),
      Some(_) => return Err(self.residue(span, "a `timeZone` that is not written in place")),
      None => None,
    };
    let options: Vec<(String, &js::Expression)> = options.into_iter().filter(|(k, _)| k != "timeZone").collect();
    // A body formats in this machine's zone, as node does: the instant moves by its offset and is written as UTC.
    let local = zone.is_none() && (self.reaches(Reach::Terminal) || !self.on_render_path());
    if local && options.is_empty() {
      let tag = match locale_entry {
        Some(Entry::Field(_, tag)) => tag,
        _ => Expr::Lit(Lit::Null),
      };
      return Ok(match defaults {
        Defaults::Time => Expr::Ext { module: "intl".to_owned(), name: "localTime".to_owned(), args: vec![value, tag] },
        _ => Expr::Ext { module: "intl".to_owned(), name: "localDate".to_owned(), args: vec![value, tag, Expr::Lit(Lit::Bool(defaults == Defaults::All))] },
      });
    }
    let value = if local {
      let at = self.temp();
      let offset = Expr::Ext { module: "time".to_owned(), name: "localOffset".to_owned(), args: vec![Expr::Var(at.clone())] };
      let shifted = Expr::Arith(ArithOp::Sub, Box::new(Expr::Var(at.clone())), Box::new(Expr::Arith(ArithOp::Mul, Box::new(offset), Box::new(Expr::Lit(Lit::Float(60_000.0))))));
      Expr::Block(vec![Stmt::Let { name: at, expr: Expr::Num(Box::new(value)) }, Stmt::Return(shifted)])
    } else {
      value
    };
    let named = |key: &str| options.iter().any(|(k, _)| k == key);
    let styled = named("dateStyle") || named("timeStyle");
    if let Some(field) = DATE_FIELDS.iter().chain(&TIME_FIELDS).find(|f| styled && named(f)) {
      return Err(self.residue(span, format!("`{field}` beside a `dateStyle` or `timeStyle`, which `Intl.DateTimeFormat` refuses with a `TypeError`")));
    }
    match defaults {
      Defaults::Date if named("timeStyle") => return Err(self.residue(span, "`timeStyle` in `toLocaleDateString`, which refuses it with a `TypeError`")),
      Defaults::Time if named("dateStyle") => return Err(self.residue(span, "`dateStyle` in `toLocaleTimeString`, which refuses it with a `TypeError`")),
      _ => {}
    }
    let mut entries: Vec<Entry> = locale_entry.into_iter().collect();
    for (key, v) in &options {
      let text = match v {
        js::Expression::StringLiteral(s) => Some(crate::lossy(s.value)),
        _ => None,
      };
      let allowed: &[&str] = match key.as_str() {
        "weekday" | "era" => &["narrow", "short", "long"],
        "year" | "day" | "hour" | "minute" | "second" => &["numeric", "2-digit"],
        "month" => &["numeric", "2-digit", "narrow", "short", "long"],
        "timeZoneName" => &["short", "long", "shortOffset", "longOffset"],
        "hourCycle" => &["h11", "h12", "h23"],
        "dateStyle" | "timeStyle" => &["full", "long", "medium", "short"],
        "hour12" | "fractionalSecondDigits" => &[],
        "dayPeriod" => return Err(self.residue(v.span(), "`dayPeriod`, CLDR's flexible day periods such as \"in the afternoon\", which the server does not write")),
        other => return Err(self.residue(span, format!("the `Intl.DateTimeFormat` option `{other}`; `weekday`, `era`, `year`, `month`, `day`, `hour`, `minute`, `second`, `fractionalSecondDigits`, `timeZoneName`, `hour12`, `hourCycle`, `dateStyle`, `timeStyle` and `timeZone` are read"))),
      };
      match key.as_str() {
        "hour12" if matches!(v, js::Expression::BooleanLiteral(_)) => {}
        "hour12" => return Err(self.residue(v.span(), "an `hour12` that is not `true` or `false` written in place")),
        "fractionalSecondDigits" if matches!(v, js::Expression::NumericLiteral(n) if matches!(n.value, 1.0 | 2.0 | 3.0)) => {}
        "fractionalSecondDigits" => return Err(self.residue(v.span(), "a `fractionalSecondDigits` that is not 1, 2 or 3 written in place")),
        _ => match text.as_deref() {
          None => return Err(self.residue(v.span(), format!("a `{key}` that is not written in place"))),
          Some(value) if !allowed.contains(&value) => {
            let reason = match (key.as_str(), value) {
              ("hourCycle", "h24") => "`hourCycle: \"h24\"`, which writes midnight as 24 and the server does not write".to_owned(),
              ("timeZoneName", "shortGeneric" | "longGeneric") => format!("`timeZoneName: \"{value}\"`, a generic zone name, which the server does not write; `short`, `long`, `shortOffset` and `longOffset` are read"),
              _ => format!("`{key}: \"{value}\"`; {} are read", list_and(&allowed.iter().map(|a| format!("`\"{a}\"`")).collect::<Vec<_>>())),
            };
            return Err(self.residue(v.span(), reason));
          }
          Some(_) => {}
        },
      }
      if key == "timeZoneName" && local {
        return Err(self.residue(v.span(), "`timeZoneName` with no `timeZone`, which names this machine's zone; give a `timeZone` written in place"));
      }
      if key == "timeStyle" && local && matches!(text.as_deref(), Some("long" | "full")) {
        return Err(self.residue(v.span(), "a `timeStyle` of `long` or `full` with no `timeZone`, which names this machine's zone; give a `timeZone` written in place"));
      }
      let name = if key == "dateStyle" { "style".to_owned() } else { key.clone() };
      entries.push(Entry::Field(name, self.expr(v)?));
    }
    let has_date = DATE_FIELDS.iter().any(|f| named(f));
    let has_time = TIME_FIELDS.iter().any(|f| named(f));
    let needs_defaults = !styled && match defaults {
      Defaults::Format => !has_date && !has_time,
      Defaults::Date => !has_date,
      Defaults::Time => !has_time,
      Defaults::All => !has_date && !has_time,
    };
    let mut timed = has_time || named("timeStyle");
    if needs_defaults {
      let added: &[&str] = match defaults {
        Defaults::Format | Defaults::Date => &["year", "month", "day"],
        Defaults::Time => &["hour", "minute", "second"],
        Defaults::All => &["year", "month", "day", "hour", "minute", "second"],
      };
      timed |= matches!(defaults, Defaults::Time | Defaults::All);
      entries.extend(added.iter().map(|f| Entry::Field((*f).to_owned(), Expr::lit_str("numeric"))));
    }
    if timed && zone.is_none() && !local {
      return Err(self.browser_only(span, "a time of day without `timeZone: \"UTC\"`, which the browser formats in the viewer's time zone"));
    }
    if options.is_empty() && zone.is_none() && !local && matches!(defaults, Defaults::Format | Defaults::Date) {
      return Err(self.browser_only(span, "a date formatted with no options, which reads the viewer's time zone and locale"));
    }
    if let Some(zone) = zone {
      entries.push(Entry::Field("timeZone".to_owned(), Expr::lit_str(zone)));
    }
    Ok(Expr::Ext { module: "intl".to_owned(), name: "date".to_owned(), args: vec![value, Expr::Object(entries)] })
  }

  /// `formatter.formatToParts(value)` of an `Intl.NumberFormat`, an `Intl.DateTimeFormat`, an `Intl.ListFormat` or an `Intl.RelativeTimeFormat`: the call that formats it, written in parts.
  pub(crate) fn format_to_parts(&mut self, formatter: &str, made: &js::NewExpression, call: &js::CallExpression) -> Lowered<Expr> {
    let mut values = Vec::with_capacity(call.arguments.len().max(1));
    for a in &call.arguments {
      values.push(self.expr(crate::syntax::arg_expr(a))?);
    }
    self.replayed(&format!("{formatter}#formatToParts"), &made.arguments, values, |me, values| me.parts_of(formatter, made, call, values))
  }

  fn parts_of(&mut self, formatter: &str, made: &js::NewExpression, call: &js::CallExpression, mut values: Vec<Expr>) -> Lowered<Expr> {
    if values.is_empty() {
      values.push(Expr::Lit(Lit::Undefined));
    }
    let formatted = self.intl_call(formatter, &made.arguments, values, made.span)?;
    match formatted {
      Expr::Ext { module, name, args } if module == "intl" && name == "date" => Ok(Expr::Ext { module, name: "dateParts".to_owned(), args }),
      Expr::Ext { module, name, args } if module == "intl" && name == "list" => Ok(Expr::Ext { module, name: "listParts".to_owned(), args }),
      Expr::Ext { module, name, args } if module == "intl" && name == "relative" => Ok(Expr::Ext { module, name: "relativeParts".to_owned(), args }),
      Expr::Ext { module, name, args } if module == "intl" && name == "numeric" && matches!(args.get(2), Some(Expr::Lit(Lit::Str(mode))) if mode == "date") => Ok(Expr::Ext { module, name: "numericParts".to_owned(), args }),
      Expr::Ext { module, name, args } if module == "intl" && matches!(name.as_str(), "number" | "currency") => {
        let options = args.last().cloned().unwrap_or(Expr::Object(Vec::new()));
        let style = match name.as_str() {
          "currency" => "currency",
          _ => match self.intl_made(formatter, &made.arguments)?.1.iter().find(|(k, _)| k == "style").map(|(_, v)| *v) {
            Some(js::Expression::StringLiteral(s)) if crate::lossy(s.value) == "percent" => "percent",
            _ => "decimal",
          },
        };
        let text = Expr::Ext { module, name, args };
        Ok(Expr::Ext { module: "intl".to_owned(), name: "numberParts".to_owned(), args: vec![text, Expr::lit_str(style), options] })
      }
      _ => Err(self.residue_with(call.span, format!("`formatToParts` of an `Intl.{formatter}` with no options in a body"), "give it a `dateStyle` or the parts it writes")),
    }
  }

  /// `formatter.resolvedOptions()` of an `Intl.NumberFormat` or an `Intl.DateTimeFormat`: the locale it resolved to, the Gregorian calendar and the Latin digits the build formats in, the options written where it is made and, for a date, its time zone.
  pub(crate) fn resolved_options(&mut self, formatter: &str, made: &js::NewExpression) -> Lowered<Expr> {
    let (locale, options) = self.intl_made(formatter, &made.arguments)?;
    if formatter == "DurationFormat" && options.iter().any(|(key, _)| !matches!(key.as_str(), "style" | "numberingSystem" | "fractionalDigits" | "localeMatcher")) {
      return Err(self.residue(made.span, "`resolvedOptions()` of an `Intl.DurationFormat` given a unit's own style or display; `style`, `numberingSystem` and `fractionalDigits` are read"));
    }
    let body = self.reaches(Reach::Terminal) || !self.on_render_path();
    let locale = match locale {
      Some(Entry::Field(_, tag)) => tag,
      _ if body => Expr::Ext { module: "intl".to_owned(), name: "systemLocale".to_owned(), args: Vec::new() },
      _ => Expr::Ext { module: "intl".to_owned(), name: "localeTag".to_owned(), args: Vec::new() },
    };
    let mut entries = vec![Entry::Field("locale".to_owned(), locale)];
    if formatter == "DateTimeFormat" && !options.iter().any(|(k, _)| k == "timeZone") {
      if !body {
        return Err(self.browser_only(made.span, "`resolvedOptions()` of a date formatter with no `timeZone`, which names the viewer's time zone"));
      }
      entries.push(Entry::Field("timeZone".to_owned(), Expr::Ext { module: "time".to_owned(), name: "zone".to_owned(), args: Vec::new() }));
    }
    for (key, value) in options {
      entries.push(Entry::Field(key, self.expr(value)?));
    }
    Ok(Expr::Ext { module: "intl".to_owned(), name: "resolvedOptions".to_owned(), args: vec![Expr::lit_str(formatter), Expr::Object(entries)] })
  }
}
