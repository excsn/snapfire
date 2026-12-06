use crate::*;

impl<'a> Lowerer<'a> {
  /// Whether `call` is one [`Lowerer::settling`] makes an act of. An async arrow called in place is one too, since it issues an act at its first `await`.
  pub(crate) fn issues_act(&self, call: &js::CallExpression) -> bool {
    if self.async_iife(call).is_some() || self.listens(call) {
      return true;
    }
    let callee = &call.callee;
    let js::Expression::Identifier(id) = crate::meaning::bare(callee) else { return false };
    let settler = |e: &js::Expression| matches!(crate::meaning::bare(e), js::Expression::Identifier(id) if self.settlers.iter().any(|s| *s == id.name.as_str()));
    settler(callee) || (self.reaches(Reach::Later) && id.name.as_str() == "setTimeout" && self.parsed.ctxt(id) == crate::Ctxt::Unresolved && matches!(call.arguments.as_slice(), [callback, _] if settler(crate::syntax::arg_expr(callback)) || matches!(crate::meaning::bare(crate::syntax::arg_expr(callback)), js::Expression::ArrowFunctionExpression(_))))
  }

  /// Whether `call` is `system.spawn` from the standard module.
  pub(crate) fn spawns(&self, call: &js::CallExpression) -> bool {
    let callee = &call.callee;
    self.meanings.as_ref().is_some_and(|meanings| meanings.names_spawn(callee))
  }

  /// `spawn(command, args, options)` in a terminal block: a fresh process id and the act [`snapfire_fsr_ir::host::Act::Spawn`] starting it, whose value is the process, [`snapfire_fsr_ir::host::PROCESS`].
  pub(crate) fn spawn_value(&mut self, call: &js::CallExpression) -> Lowered<Expr> {
    let id = self.temp();
    let mut fields = vec![Entry::Field("id".to_owned(), Expr::Var(id.clone()))];
    for (i, key) in ["command", "args", "options"].iter().enumerate() {
      let value = match call.arguments.get(i) {
        Some(arg) if crate::syntax::is_spread(arg) => return Err(self.residue(crate::syntax::arg_expr(arg).span(), "a spread into `spawn`")),
        Some(arg) => self.expr(crate::syntax::arg_expr(arg))?,
        None => Expr::Lit(Lit::Null),
      };
      fields.push(Entry::Field((*key).to_owned(), value));
    }
    let random = Expr::Ext { module: "crypto".to_owned(), name: "random".to_owned(), args: vec![Expr::Lit(Lit::Int(8))] };
    let spawn = Stmt::Act { action: snapfire_fsr_ir::host::Act::Spawn.name().to_owned(), input: Expr::Object(fields) };
    Ok(Expr::Block(vec![Stmt::Let { name: id.clone(), expr: random }, spawn, Stmt::Return(Expr::Object(vec![Entry::Field(snapfire_fsr_ir::host::PROCESS.to_owned(), Expr::Var(id))]))]))
  }

  /// The process, the report and the listener of `sub.on(event, f)`, `sub.stdout.on("data", f)` or `sub.stderr.on("data", f)` on a local a block bound to a spawn; also `stdout.on("resize", f)` and `stdout.off("resize", f)` on the terminal's output, `true` for `off`; the report `None` for `setEncoding`, which a terminal takes as read.
  pub(crate) fn listener<'c>(&self, call: &'c js::CallExpression<'c>) -> Option<(&'c js::Expression<'c>, Option<snapfire_fsr_ir::host::Report>, Option<&'c js::Expression<'c>>, bool)> {
    use snapfire_fsr_ir::host::Report;
    let callee = &call.callee;
    let Some(method) = (crate::meaning::bare(callee)).as_member_expression() else { return None };
    let event = call.arguments.first().and_then(|a| string_literal(crate::syntax::arg_expr(a)));
    if let (Some(on @ ("on" | "off")), Some(event)) = (self.member_name(method).as_deref(), event.as_deref()) {
      if event == Report::Resize.name() {
        return Some((method.object(), Some(Report::Resize), call.arguments.get(1).map(|a| crate::syntax::arg_expr(a)), on == "off"));
      }
    }
    let (process, stream) = match crate::meaning::bare(method.object()) {
      process @ js::Expression::Identifier(id) if self.spawned.iter().any(|s| *s == id.name.as_str()) => (process, None),
      inner_expr if inner_expr.is_member_expression() => { let inner = inner_expr.as_member_expression().expect("matched as a member"); match (crate::meaning::bare(inner.object()), self.member_name(inner).as_deref()) {
        (process @ js::Expression::Identifier(id), Some(stream @ ("stdout" | "stderr"))) if self.spawned.iter().any(|s| *s == id.name.as_str()) => (process, Some(if stream == "stdout" { Report::Stdout } else { Report::Stderr })),
        _ => return None,
      } },
      _ => return None,
    };
    let report = match (stream, self.member_name(method).as_deref(), event.as_deref()) {
      (Some(_), Some("setEncoding"), _) => return Some((process, None, None, false)),
      (Some(stream), Some("on"), Some("data")) => stream,
      (None, Some("on"), Some(event)) => Report::parse(event)?,
      _ => return None,
    };
    Some((process, Some(report), call.arguments.get(1).map(|a| crate::syntax::arg_expr(a)), false))
  }

  /// Whether `call` is a listener [`Lowerer::listener`] reads.
  pub(crate) fn listens(&self, call: &js::CallExpression) -> bool {
    self.reaches(Reach::Process) && self.listener(call).is_some()
  }

  /// A listener on a spawned process as the act [`snapfire_fsr_ir::host::Act::Listen`]. Its callback is a continuation with `code` and `signal` bound from an exit's report; a promise's `resolve` or `reject` settles the promise instead. `None` for any other call.
  pub(crate) fn listening(&mut self, call: &js::CallExpression) -> Lowered<Option<Stmt>> {
    if !self.reaches(Reach::Process) {
      return Ok(None);
    }
    let Some((process, report, callback, removes)) = self.listener(call) else { return Ok(None) };
    let Some(report) = report else { return Ok(Some(Stmt::Expr(Expr::Lit(Lit::Null)))) };
    let Some(callback) = callback else { return Err(self.residue(call.span, "a process listener without a function")) };
    if removes {
      return Err(self.residue(call.span, "an `off` outside a component's handler"));
    }
    let process = self.expr(process)?;
    let mut fields = vec![Entry::Field("process".to_owned(), process), Entry::Field("report".to_owned(), Expr::lit_str(report.name()))];
    if matches!(crate::meaning::bare(callback), js::Expression::Identifier(id) if self.settlers.iter().any(|s| *s == id.name.as_str())) {
      fields.push(Entry::Field("settle".to_owned(), self.expr(callback)?));
      return Ok(Some(Stmt::Act { action: snapfire_fsr_ir::host::Act::Listen.name().to_owned(), input: Expr::Object(fields) }));
    }
    let js::Expression::ArrowFunctionExpression(arrow) = crate::meaning::bare(callback) else { return Err(self.residue(callback.span(), "a process listener that is not an arrow written in place or a promise's `resolve` or `reject`")) };
    let params: Vec<String> = crate::params_of(&arrow.params).iter().map(|p| match (p.pattern, p.default.is_none() && !p.rest) {
      (js::BindingPattern::BindingIdentifier(name), true) => Ok(name.name.to_string()),
      _ => Err(self.residue(p.span, "a process listener's parameter that is not a name")),
    }).collect::<Lowered<_>>()?;
    let exits = matches!(report, snapfire_fsr_ir::host::Report::Exit | snapfire_fsr_ir::host::Report::Close);
    let (event, carry) = self.continuation(call.span, None, |this| {
      let value = Expr::Var("$resume".to_owned()).field("value");
      for (i, param) in params.iter().enumerate() {
        let bound = match (exits, i) {
          (true, 0) => value.clone().field("code"),
          (true, _) => value.clone().field("signal"),
          (false, _) => value.clone(),
        };
        this.scope.push((param.clone(), bound));
      }
      match crate::syntax::arrow_body_of(arrow) {
        crate::syntax::ArrowBody::Block(b) => this.async_stmts(&b.body),
        crate::syntax::ArrowBody::Expr(e) => {
          let b = this.build();
          this.async_stmts(&[b.expr_stmt(b.copy(e))])
        }
      }
    })?;
    fields.push(Entry::Field("event".to_owned(), Expr::lit_str(event)));
    fields.push(Entry::Field("carry".to_owned(), carry));
    Ok(Some(Stmt::Act { action: snapfire_fsr_ir::host::Act::Listen.name().to_owned(), input: Expr::Object(fields) }))
  }

  /// `p.then(f)` in a terminal page: a fresh promise and a continuation on `p` running `f` with what `p` resolved to, which settles the fresh one with what `f` returns; one `p` rejects rejects it as well.
  pub(crate) fn then_call(&mut self, call: &js::CallExpression) -> Lowered<Option<Expr>> {
    let (true, callee) = (self.reaches(Reach::Later), &call.callee) else { return Ok(None) };
    let Some(member) = (crate::meaning::bare(callee)).as_member_expression() else { return Ok(None) };
    if self.member_name(member).as_deref() != Some("then") || call.arguments.len() != 1 {
      return Ok(None);
    }
    let Some(js::Expression::ArrowFunctionExpression(f)) = call.arguments.first().map(|a| crate::meaning::bare(crate::syntax::arg_expr(a))) else { return Ok(None) };
    let awaited = self.expr(member.object())?;
    let done = self.temp();
    let param = match crate::params_of(&f.params).as_slice() {
      [] => None,
      [crate::Param { pattern: js::BindingPattern::BindingIdentifier(name), default: None, rest: false, .. }] => Some(name.name.to_string()),
      _ => return Err(self.residue(call.span, "a `then` callback whose parameter is not one name")),
    };
    let finished = Expr::Var(done.clone());
    let (event, carry) = self.continuation(call.span, param, |this| {
      let stmts = match crate::syntax::arrow_body_of(f) {
        crate::syntax::ArrowBody::Block(b) => b.body,
        crate::syntax::ArrowBody::Expr(e) => {
          let b = this.build();
          b.stmts([b.return_stmt(Some(b.copy(e)), e.span())])
        }
      };
      let ran = this.async_to(stmts, Some(finished.clone()))?;
      let resumed = Expr::Var("$resume".to_owned());
      let rejected = Stmt::Act { action: snapfire_fsr_ir::host::Act::Settle.name().to_owned(), input: Expr::Object(vec![Entry::Field("settle".to_owned(), Expr::Object(vec![Entry::Field(snapfire_fsr_ir::host::SETTLES.to_owned(), finished.clone()), Entry::Field("ok".to_owned(), Expr::Lit(Lit::Bool(false)))])), Entry::Field("value".to_owned(), resumed.clone().field("value"))]) };
      Ok(Expr::Ternary(Box::new(resumed.field("ok")), Box::new(ran), Box::new(Expr::Block(vec![rejected]))))
    })?;
    let then = Stmt::Act { action: snapfire_fsr_ir::host::Act::Then.name().to_owned(), input: Expr::Object(vec![Entry::Field("deferred".to_owned(), awaited), Entry::Field("event".to_owned(), Expr::lit_str(event)), Entry::Field("carry".to_owned(), carry)]) };
    Ok(Some(Expr::Block(vec![Stmt::Let { name: done.clone(), expr: self.new_deferred() }, then, Stmt::Return(Expr::Var(done))])))
  }

  /// A fresh deferred, `{ "$deferred": id }`.
  pub(crate) fn new_deferred(&self) -> Expr {
    let id = Expr::Ext { module: "crypto".to_owned(), name: "random".to_owned(), args: vec![Expr::Lit(Lit::Int(8))] };
    Expr::Object(vec![Entry::Field(snapfire_fsr_ir::render::DEFERRED.to_owned(), id)])
  }

  /// Ink's `suspendTerminal(f)` in a terminal page: `f` run as an async function, then a [`snapfire_fsr_ir::host::Act::Suspend`] asking the terminal to give up the screen until `f`'s promise settles. The call's own promise settles as `f`'s does once the screen is back.
  pub(crate) fn suspend_call(&mut self, call: &js::CallExpression) -> Lowered<Option<Expr>> {
    let callee = &call.callee;
    let js::Expression::Identifier(id) = crate::meaning::bare(callee) else { return Ok(None) };
    if !self.reaches(Reach::Process) {
      return Ok(None);
    }
    let suspends = match self.scope.iter().rev().find(|(n, _)| *n == id.name.as_str()) {
      Some((_, bound)) => crate::terminal::primitive_ref(bound).as_deref() == Some("suspendTerminal"),
      None => self.meanings.as_ref().and_then(|meanings| meanings.of_ident(id)) == Some(&meaning::Meaning::Library(meaning::Construct::Suspend)),
    };
    if !suspends {
      return Ok(None);
    }
    let Some(js::Expression::ArrowFunctionExpression(f)) = call.arguments.first().map(|a| crate::meaning::bare(crate::syntax::arg_expr(a))) else { return Err(self.residue(call.span, "`suspendTerminal` of something other than an arrow written in place")) };
    let inner = self.async_value(f)?;
    let (until, settles) = (self.temp(), self.temp());
    let suspend = Stmt::Act { action: snapfire_fsr_ir::host::Act::Suspend.name().to_owned(), input: Expr::Object(vec![Entry::Field("until".to_owned(), Expr::Var(until.clone())), Entry::Field("settles".to_owned(), Expr::Var(settles.clone()))]) };
    Ok(Some(Expr::Block(vec![Stmt::Let { name: until, expr: inner }, Stmt::Let { name: settles.clone(), expr: self.new_deferred() }, suspend, Stmt::Return(Expr::Var(settles))])))
  }

  /// An async arrow as a value: its statements run as an async function. The promise it returns settles with what the function returns; it rejects with what an awaited promise the function does not catch rejects with.
  pub(crate) fn async_value(&mut self, f: &js::ArrowFunctionExpression) -> Lowered<Expr> {
    let done = self.temp();
    let ran = match crate::syntax::arrow_body_of(f) {
      crate::syntax::ArrowBody::Block(b) => self.async_to(&b.body, Some(Expr::Var(done.clone())))?,
      crate::syntax::ArrowBody::Expr(e) => {
        let b = self.build();
        self.async_to(&[b.return_stmt(Some(b.copy(e)), e.span())], Some(Expr::Var(done.clone())))?
      }
    };
    Ok(Expr::Block(vec![Stmt::Let { name: done.clone(), expr: self.new_deferred() }, Stmt::Expr(ran), Stmt::Return(Expr::Var(done))]))
  }

  /// `(async () => { … })()`: an async arrow called where it is written, in a terminal page.
  pub(crate) fn async_iife<'c>(&self, call: &'c js::CallExpression<'c>) -> Option<&'c js::ArrowFunctionExpression<'c>> {
    let callee = &call.callee;
    match crate::meaning::bare(callee) {
      js::Expression::ArrowFunctionExpression(arrow) if self.reaches(Reach::Later) && arrow.r#async && call.arguments.is_empty() && crate::params_of(&arrow.params).is_empty() => Some(arrow),
      _ => None,
    }
  }

  /// An async function's statements run as far as its first `await`, which hands the awaited promise a continuation, [`snapfire_fsr_ir::host::Act::Then`], holding the rest. The rest lowers as a handler named [`snapfire_fsr_ir::host::Event::Resume`] in [`Lowerer::continuations`]; the names it reads that are not module cells are carried to it with the act.
  pub(crate) fn async_stmts(&mut self, stmts: &[js::Statement]) -> Lowered<Expr> {
    self.async_to(stmts, None)
  }

  /// [`Lowerer::async_stmts`] for a function whose promise is `done`: what it returns settles it. A throw or an awaited promise that rejects, outside every `try`, rejects it.
  pub(crate) fn async_to(&mut self, stmts: &[js::Statement], done: Option<Expr>) -> Lowered<Expr> {
    let floor = self.async_floor.replace(self.scope.len());
    let region = std::mem::take(&mut self.region);
    let lowered = match crate::awaits::lifted(self.parsed, stmts) {
      Some(lifted) => self.async_step(lifted, done),
      None => self.async_step(stmts, done),
    };
    self.async_floor = floor;
    self.region = region;
    lowered
  }

  /// The statements one step of an async function starts with, in their own scope: a throw among them goes where [`Self::rejects`] says.
  fn async_step(&mut self, stmts: &[js::Statement], done: Option<Expr>) -> Lowered<Expr> {
    let ran = self.async_scoped(stmts, done.clone())?;
    Ok(self.guarded(ran, &done))
  }

  fn async_scoped(&mut self, stmts: &[js::Statement], done: Option<Expr>) -> Lowered<Expr> {
    let depth = self.scope.len();
    let lowered = self.async_path(stmts, done);
    self.scope.truncate(depth);
    lowered
  }

  /// `ran` inside a `try` whose handler is [`Self::rejects`] for what was thrown; `ran` itself where a throw goes on up.
  fn guarded(&mut self, ran: Expr, done: &Option<Expr>) -> Expr {
    let thrown = self.temp();
    match self.rejects(done, Expr::Var(thrown.clone())) {
      Some(reject) => Expr::Block(vec![Stmt::Try { body: vec![Stmt::Expr(ran)], name: Some(thrown), handler: Some(vec![reject]), finally: Vec::new() }]),
      None => ran,
    }
  }

  /// What a throw of `value` does where the statements stand: run the `catch` around them, else reject `done`. `None` outside both.
  fn rejects(&self, done: &Option<Expr>, value: Expr) -> Option<Stmt> {
    match (&self.region.catcher, done) {
      (Some(catcher), _) => {
        let mut extra = vec![(catcher.thrown.clone(), value)];
        extra.extend(catcher.flags.iter().map(|flag| (flag.clone(), Expr::Lit(Lit::Bool(true)))));
        Some(self.runs(&catcher.to, extra))
      }
      (None, Some(done)) => Some(settles(done, false, value)),
      (None, None) => None,
    }
  }

  /// What a path that ends without a `return` does: run the region's tail, else settle `done` with `undefined`.
  fn falls_off(&self, done: &Option<Expr>) -> Vec<Stmt> {
    match (&self.region.tail, done) {
      (Some(tail), _) => vec![self.runs(tail, Vec::new())],
      (None, Some(done)) => vec![settles(done, true, Expr::Lit(Lit::Undefined))],
      (None, None) => Vec::new(),
    }
  }

  /// The act that runs `to` next, carrying each local it reads as it is bound here and `extra` beside them.
  fn runs(&self, to: &Resumed, extra: Vec<(String, Expr)>) -> Stmt {
    let mut carry: Vec<Entry> = to.names.iter().map(|name| Entry::Field(name.clone(), self.scope.iter().rev().find(|(held, _)| held == name).map_or_else(|| Expr::Var(name.clone()), |(_, bound)| bound.clone()))).collect();
    carry.extend(extra.into_iter().map(|(key, value)| Entry::Field(key, value)));
    Stmt::Act { action: snapfire_fsr_ir::host::Act::Run.name().to_owned(), input: Expr::Object(vec![Entry::Field("event".to_owned(), Expr::lit_str(to.event.clone())), Entry::Field("carry".to_owned(), Expr::Object(carry))]) }
  }

  /// The continuation `event` running `body`, carried the names `body` reads. Each of `binds` is a local it declares from a carry key.
  fn resumed(&mut self, event: String, binds: &[(String, String)], body: Expr) -> Resumed {
    let mut names = Vec::new();
    body.free_vars(&mut names);
    names.sort();
    names.dedup();
    names.retain(|name| name != "$resume" && name != "$event" && !binds.iter().any(|(local, _)| local == name) && !self.cells.iter().any(|(cell, _)| cell == name));
    let to = Resumed { event, names };
    self.resumes(&to, binds, body);
    to
  }

  /// Holds `body` as the handler `to` names: it declares the carried names and `binds`, then runs.
  fn resumes(&mut self, to: &Resumed, binds: &[(String, String)], body: Expr) {
    if self.continuations.iter().any(|held| held.event == to.event) {
      return;
    }
    let carry = Expr::Var("$resume".to_owned()).field("carry");
    let mut stmts = vec![Stmt::Let { name: "$resume".to_owned(), expr: Expr::Var("$event".to_owned()) }];
    stmts.extend(to.names.iter().map(|name| Stmt::Let { name: name.clone(), expr: carry.clone().field(name.clone()) }));
    stmts.extend(binds.iter().map(|(local, key)| Stmt::Let { name: local.clone(), expr: carry.clone().field(key.clone()) }));
    stmts.push(Stmt::Expr(body));
    stmts.push(Stmt::Return(Expr::Object(Vec::new())));
    self.continuations.push(snapfire_fsr_ir::ast::Handler { event: to.event.clone(), body: stmts });
  }

  /// A loop that awaits. Its head is a continuation named for the loop, run through `$run` with the live locals carried: when the test holds it runs one pass, the body and the step, whose every way through ends by running the head again; otherwise it runs the statements after the loop. A `break` runs the head told to take those statements whatever the test says. The locals the head reads are carried by value, so a `let` the body writes reaches the next pass and the statements after.
  fn awaiting_loop_in(&mut self, stmts: &[js::Statement], at: usize, looped: AwaitingLoop, done: Option<Expr>) -> Lowered<Expr> {
    if let Some(span) = looped.unrouted {
      return Err(self.residue(span, "a `break` or `continue` with a label inside a loop that awaits or a `continue` inside a `switch` there"));
    }
    if looped.over.as_ref().is_some_and(|over| self.kind_of(over) == Some(Kind::Map)) {
      return Err(self.residue(looped.span, "`for...of` over a `Map` in a loop that awaits; iterate `[...map.entries()]`"));
    }
    let before = self.before_await(&stmts[..at])?;
    let init = self.before_await(&looped.init)?;
    let at_loop = crate::lo(looped.span);
    // Every variable in scope is carried, the function's promise among them: a pass may read or write any of them and a copy of one it does not touch costs nothing.
    let mut names: Vec<String> = self.scope.iter().filter_map(|(name, expr)| matches!(expr, Expr::Var(var) if var == name).then(|| name.clone())).collect();
    if let Some(done) = &done {
      done.free_vars(&mut names);
    }
    names.retain(|name| name != "$resume" && name != "$event" && !self.cells.iter().any(|(cell, _)| cell == name));
    names.sort();
    names.dedup();
    let head = Resumed { event: snapfire_fsr_ir::host::Event::Resume(format!("{}@{at_loop}", self.parsed.file)).name(), names };
    let broke = format!("$broke{at_loop}");
    let depth = self.scope.len();
    let outer = self.region.clone();
    self.region.tail = Some(head.clone());
    self.region.looping = Some(Looping { head: head.clone(), broke: broke.clone() });
    let pass = self.expr(&looped.test).and_then(|cond| self.async_step(&looped.pass, done.clone()).map(|pass| (cond, pass)));
    self.region = outer;
    let rest = pass.and_then(|pass| self.async_step(&stmts[at + 1..], done.clone()).map(|rest| (pass, rest)));
    self.scope.truncate(depth);
    let ((cond, pass), rest) = rest?;
    let passes = Expr::Logic(LogicOp::And, Box::new(Expr::Not(Box::new(Expr::Var(broke.clone())))), Box::new(cond));
    let body = self.guarded(Expr::Block(vec![Stmt::If { cond: passes, then: vec![Stmt::Expr(pass)], r#else: vec![Stmt::Expr(rest)] }]), &done);
    self.resumes(&head, &[(broke.clone(), broke)], body);
    let mut entry = Vec::new();
    splice(before, &mut entry);
    splice(init, &mut entry);
    entry.push(self.runs(&head, Vec::new()));
    Ok(Expr::Block(entry))
  }

  /// A `try` an async function awaits or leaves from. The statements after it, its `finally` first, are a continuation every way through it ends by running. Its `catch` is another, which a throw in its block runs with what was thrown. A `finally` with no `catch` before it runs with the throw carried and throws it again once it is done.
  fn awaiting_try(&mut self, stmts: &[js::Statement], at: usize, t: &js::TryStatement, done: Option<Expr>) -> Lowered<Expr> {
    let b = self.build();
    let finally: Vec<js::Statement<'a>> = t.finalizer.iter().flat_map(|f| f.body.iter().map(|s| b.copy(s))).collect();
    let inside = || t.block.body.iter().chain(t.handler.iter().flat_map(|h| h.body.body.iter()));
    if !finally.is_empty() && inside().any(crate::component::holds_return) {
      return Err(self.residue(t.span, "a `return` inside a `try` whose `finally` follows an `await`"));
    }
    if !finally.is_empty() && inside().any(holds_loop_exit) {
      return Err(self.residue(t.span, "a `break` or `continue` inside a `try` with a `finally`, in a loop that awaits"));
    }
    let before = self.before_await(&stmts[..at])?;
    let at_try = crate::lo(t.span);
    let event = |part: &str| snapfire_fsr_ir::host::Event::Resume(format!("{}@{at_try}/{part}", self.parsed.file)).name();
    let (after_event, catch_event) = (event("after"), event("catch"));
    let (threw, pending) = (format!("$threw{at_try}"), format!("$pending{at_try}"));
    let outer = self.region.clone();

    let mut after: Vec<js::Statement<'a>> = finally.iter().map(|s| b.copy(s)).collect();
    let mut binds = Vec::new();
    let depth = self.scope.len();
    if !finally.is_empty() {
      let rethrow = js::Statement::new_throw_statement(t.span, b.ident(&pending, t.span), &b.ast());
      after.push(js::Statement::new_if_statement(t.span, b.ident(&threw, t.span), rethrow, None, &b.ast()));
      for name in [&threw, &pending] {
        self.scope.push((name.clone(), Expr::Var(name.clone())));
        binds.push((name.clone(), name.clone()));
      }
    }
    after.extend(stmts[at + 1..].iter().map(|s| b.copy(s)));
    let ran = self.async_step(&after, done.clone());
    self.scope.truncate(depth);
    let join = self.resumed(after_event, &binds, ran?);
    let through_finally = (!finally.is_empty()).then(|| Catcher { to: join.clone(), thrown: pending, flags: vec![threw] });

    let catcher = match &t.handler {
      Some(handler) => {
        let (param, first) = caught(self.parsed, handler.param.as_ref());
        let handled: Vec<js::Statement<'a>> = first.into_iter().chain(handler.body.body.iter().map(|s| b.copy(s))).collect();
        let thrown = format!("$thrown{at_try}");
        self.region.tail = Some(join.clone());
        self.region.catcher = through_finally.clone().or_else(|| outer.catcher.clone());
        let depth = self.scope.len();
        if let Some(param) = &param {
          self.scope.push((param.clone(), Expr::Var(param.clone())));
        }
        let ran = self.async_step(&handled, done.clone());
        self.scope.truncate(depth);
        self.region = outer.clone();
        let binds: Vec<(String, String)> = param.into_iter().map(|param| (param, thrown.clone())).collect();
        Catcher { to: self.resumed(catch_event, &binds, ran?), thrown, flags: Vec::new() }
      }
      None => through_finally.expect("a `try` has a `catch` or a `finally`"),
    };

    self.region.tail = Some(join);
    self.region.catcher = Some(catcher);
    let ran = self.async_step(&t.block.body, done);
    self.region = outer;
    Ok(spliced(before, vec![Stmt::Expr(ran?)]))
  }

  /// The end of a path with no `await` left and nothing to split at. Outside every loop and `try` that awaits it is the value the statements return, which settles `done`. Inside one the statements run and the region's tail follows.
  fn async_end(&mut self, stmts: &[js::Statement], done: Option<Expr>, routed: bool) -> Lowered<Expr> {
    let floor = self.async_floor.unwrap_or(self.scope.len());
    if !routed {
      let value = crate::component::block_to_expr_from(self, stmts, floor)?;
      return Ok(match &done {
        None => value,
        Some(done) => {
          let returned = self.temp();
          Expr::Block(vec![Stmt::Let { name: returned.clone(), expr: value }, settles(done, true, Expr::Var(returned))])
        }
      });
    }
    if stmts.iter().any(|stmt| return_in_loop(stmt).is_some()) {
      return self.returning_end(stmts, done, floor);
    }
    let ran = self.before_await(stmts)?;
    let falls = self.falls_off(&done);
    Ok(spliced(ran, falls))
  }

  /// [`Self::async_end`] inside a loop or a `try` that awaits when a `return` sits in a loop or a `switch`, where no path splits: the statements as the value they return, `[v]`. They are `null` when they end without one. A local they write is a cell for this step, so the tail carries what they wrote.
  fn returning_end(&mut self, stmts: &[js::Statement], done: Option<Expr>, floor: usize) -> Lowered<Expr> {
    let (depth, cells_at) = (self.scope.len(), self.cells.len());
    let mut out = Vec::new();
    for name in crate::written_names(stmts) {
      let Some(bound @ Expr::Var(_)) = self.scope.iter().rev().find(|(held, _)| *held == name).map(|(_, bound)| bound.clone()) else { continue };
      let handle = self.temp();
      out.push(Stmt::Let { name: handle.clone(), expr: Expr::Cell(Box::new(bound)) });
      self.cells.push((name.clone(), Expr::Var(handle.clone())));
      self.scope.push((name, Expr::ReadCell(Box::new(Expr::Var(handle)))));
    }
    let ended = crate::component::wrapped_paths(self, stmts, floor);
    let falls = self.falls_off(&done);
    self.scope.truncate(depth);
    self.cells.truncate(cells_at);
    let held = self.temp();
    let returned = Expr::Index(Box::new(Expr::Var(held.clone())), Box::new(Expr::Lit(Lit::Int(0))));
    let on_return = match &done {
      Some(done) => settles(done, true, returned),
      None => Stmt::Return(returned),
    };
    out.push(Stmt::Let { name: held.clone(), expr: ended? });
    out.push(Stmt::If { cond: Expr::Compare(CompareOp::Eq, Box::new(Expr::Var(held)), Box::new(Expr::Lit(Lit::Null))), then: falls, r#else: vec![on_return] });
    Ok(Expr::Block(out))
  }

  /// The statements before an `await`, as `let`s and effects whose names stay in scope for the awaited value and the continuation.
  pub(crate) fn before_await(&mut self, stmts: &[js::Statement]) -> Lowered<Expr> {
    let mut out = Vec::with_capacity(stmts.len());
    for stmt in stmts {
      match stmt {
        js::Statement::VariableDeclaration(var) => self.declarations_into(var, &mut out)?,
        stmt => out.push(self.stmt(stmt)?),
      }
    }
    Ok(Expr::Block(out))
  }

  /// One path through an async function's statements, as far as the first statement that awaits or leaves. Leaving is a `return` and the `break` or `continue` of a loop that awaits. Outside every loop and `try` that awaits, a `return` with no `await` after it is left to [`Self::async_end`].
  fn async_path(&mut self, stmts: &[js::Statement], done: Option<Expr>) -> Lowered<Expr> {
    let routed = self.region.tail.is_some() || self.region.catcher.is_some();
    // With no `await` left, a `return` inside a loop or a `switch` is one [`Self::returning_end`] takes with every other `return` beside it.
    let returns_whole = || stmts.iter().any(|stmt| return_in_loop(stmt).is_some()) && !stmts.iter().any(holds_loop_exit);
    let at = match (stmts.iter().position(awaits), stmts.iter().position(holds_exit)) {
      (Some(awaiting), Some(leaving)) => Some(awaiting.min(leaving)),
      (Some(awaiting), None) => Some(awaiting),
      (None, Some(leaving)) if routed && !returns_whole() => Some(leaving),
      (None, _) => None,
    };
    let Some(at) = at else { return self.async_end(stmts, done, routed) };
    if let Some(span) = stmts[..at].iter().find_map(return_in_loop) {
      return Err(self.residue(span, "a `return` inside a loop or a `switch` with an `await` after it"));
    }
    let b = self.build();
    match &stmts[at] {
      js::Statement::ReturnStatement(ret) if !awaits(&stmts[at]) => {
        let before = self.before_await(&stmts[..at])?;
        let value = match &ret.argument {
          Some(argument) => self.expr(argument)?,
          None => Expr::Lit(Lit::Undefined),
        };
        return Ok(spliced(before, vec![match &done {
          Some(done) => settles(done, true, value),
          None => Stmt::Expr(value),
        }]));
      }
      js::Statement::BreakStatement(exit) => {
        let Some(looping) = self.region.looping.clone() else { return Err(self.residue(exit.span, "a `break` outside a loop that awaits")) };
        let before = self.before_await(&stmts[..at])?;
        let left = self.runs(&looping.head, vec![(looping.broke, Expr::Lit(Lit::Bool(true)))]);
        return Ok(spliced(before, vec![left]));
      }
      js::Statement::ContinueStatement(exit) => {
        let Some(looping) = self.region.looping.clone() else { return Err(self.residue(exit.span, "a `continue` outside a loop that awaits")) };
        let before = self.before_await(&stmts[..at])?;
        let again = self.runs(&looping.head, Vec::new());
        return Ok(spliced(before, vec![again]));
      }
      js::Statement::BlockStatement(block) if !awaits(&stmts[at]) => {
        let joined: Vec<js::Statement<'a>> = stmts[..at].iter().chain(block.body.iter()).chain(stmts[at + 1..].iter()).map(|s| b.copy(s)).collect();
        return self.async_path(&joined, done);
      }
      _ => {}
    }
    if let Some(looped) = awaiting_loop(self.parsed, &stmts[at]) {
      return self.awaiting_loop_in(stmts, at, looped, done);
    }
    if let js::Statement::TryStatement(t) = &stmts[at] {
      return self.awaiting_try(stmts, at, t, done);
    }
    if let js::Statement::IfStatement(branch) = &stmts[at] {
      let before = self.before_await(&stmts[..at])?;
      let cond = self.expr(&branch.test)?;
      let arm = |this: &mut Self, arm: Option<&js::Statement>| -> Lowered<Expr> {
        let mut joined: Vec<js::Statement<'a>> = match arm {
          Some(js::Statement::BlockStatement(block)) => block.body.iter().map(|s| b.copy(s)).collect(),
          Some(other) => vec![b.copy(other)],
          None => Vec::new(),
        };
        joined.extend(stmts[at + 1..].iter().map(|s| b.copy(s)));
        this.async_scoped(&joined, done.clone())
      };
      let then = arm(self, Some(&branch.consequent))?;
      let otherwise = arm(self, branch.alternate.as_ref())?;
      return Ok(spliced(before, vec![Stmt::If { cond, then: vec![Stmt::Expr(then)], r#else: vec![Stmt::Expr(otherwise)] }]));
    }
    let Awaited { argument: awaited, bound, first: assigned } = match crate::awaited(self.parsed, &stmts[at]) {
      Ok(found) => found,
      Err((span, why)) => return Err(self.residue(span, why)),
    };
    let before = self.before_await(&stmts[..at])?;
    let kind = self.kind_of(awaited);
    let deferred = self.awaited_operand(awaited)?;
    let joined: Vec<js::Statement<'a>> = assigned.into_iter().chain(stmts[at + 1..].iter().map(|s| b.copy(s))).collect();
    let rest = &joined[..];
    let noted_as = bound.clone();
    let (event, carry) = self.continuation(stmts[at].span(), bound, |this| {
      let noted = this.kinds.len();
      if let (Some(kind), Some(name)) = (kind, &noted_as) {
        this.kinds.push((name.clone(), Expr::Var(name.clone()), kind));
      }
      let ran = this.async_step(rest, done.clone());
      this.kinds.truncate(noted);
      let ran = ran?;
      let resumed = Expr::Var("$resume".to_owned());
      Ok(match this.rejects(&done, resumed.clone().field("value")) {
        Some(reject) => Expr::Ternary(Box::new(resumed.field("ok")), Box::new(ran), Box::new(Expr::Block(vec![reject]))),
        None => ran,
      })
    })?;
    let then = Stmt::Act { action: snapfire_fsr_ir::host::Act::Then.name().to_owned(), input: Expr::Object(vec![Entry::Field("deferred".to_owned(), deferred), Entry::Field("event".to_owned(), Expr::lit_str(event)), Entry::Field("carry".to_owned(), carry)]) };
    Ok(spliced(before, vec![then]))
  }

  /// Code the host runs later, the rest of an async function or a timer's callback, as a handler named [`snapfire_fsr_ir::host::Event::Resume`] for `at` in [`Lowerer::continuations`]. `bound` names the settled value it is handed. Every other name it reads that is not a module cell is carried to it. Returns the event and the carry the act that schedules it passes.
  pub(crate) fn continuation(&mut self, at: Span, bound: Option<String>, lower: impl FnOnce(&mut Self) -> Lowered<Expr>) -> Lowered<(String, Expr)> {
    let resume = "$resume".to_owned();
    let depth = self.scope.len();
    // The settled value is a variable of the continuation, not the expression `$resume.value`: a later continuation carries the variable, where the expression would read its own settled value.
    if let Some(name) = &bound {
      self.scope.push((name.clone(), Expr::Var(name.clone())));
    }
    let rest = lower(self);
    self.scope.truncate(depth);
    let rest = rest?;
    let mut free = Vec::new();
    rest.free_vars(&mut free);
    free.sort();
    free.dedup();
    let carried: Vec<String> = free.into_iter().filter(|name| *name != resume && bound.as_ref() != Some(name) && !self.cells.iter().any(|(cell, _)| cell == name)).collect();
    let mut body = vec![Stmt::Let { name: resume.clone(), expr: Expr::Var("$event".to_owned()) }];
    for name in &carried {
      body.push(Stmt::Let { name: name.clone(), expr: Expr::Var(resume.clone()).field("carry").field(name.clone()) });
    }
    if let Some(name) = &bound {
      body.push(Stmt::Let { name: name.clone(), expr: Expr::Var(resume.clone()).field("value") });
    }
    body.push(Stmt::Expr(rest));
    body.push(Stmt::Return(Expr::Object(Vec::new())));
    let event = snapfire_fsr_ir::host::Event::Resume(format!("{}@{}", self.parsed.file, crate::lo(at))).name();
    if !self.continuations.iter().any(|held| held.event == event) {
      self.continuations.push(snapfire_fsr_ir::ast::Handler { event: event.clone(), body });
    }
    let carry = Expr::Object(carried.iter().map(|name| Entry::Field(name.clone(), Expr::Var(name.clone()))).collect());
    Ok((event, carry))
  }

  /// In a promise's executor, `resolve(v)` or `reject(e)` as an [`snapfire_fsr_ir::host::Act::Settle`] and `setTimeout(resolve, ms)` as a timer that settles; `None` for any other call.
  pub(crate) fn settling(&mut self, call: &js::CallExpression) -> Lowered<Option<Stmt>> {
    let callee = &call.callee;
    let js::Expression::Identifier(id) = crate::meaning::bare(callee) else { return Ok(None) };
    let settler = |this: &Self, e: &js::Expression| matches!(crate::meaning::bare(e), js::Expression::Identifier(id) if this.settlers.iter().any(|s| *s == id.name.as_str()));
    if settler(self, callee) {
      let value = match call.arguments.first() {
        Some(arg) => self.expr(crate::syntax::arg_expr(arg))?,
        None => Expr::Lit(Lit::Null),
      };
      let settle = self.expr(callee)?;
      let input = Expr::Object(vec![Entry::Field("settle".to_owned(), settle), Entry::Field("value".to_owned(), value)]);
      return Ok(Some(Stmt::Act { action: snapfire_fsr_ir::host::Act::Settle.name().to_owned(), input }));
    }
    if id.name.as_str() == "setTimeout" && self.parsed.ctxt(id) == crate::Ctxt::Unresolved && self.reaches(Reach::Later) {
      if let [callback, delay] = call.arguments.as_slice() {
        if settler(self, crate::syntax::arg_expr(callback)) {
          let input = Expr::Object(vec![Entry::Field("settle".to_owned(), self.expr(crate::syntax::arg_expr(callback))?), Entry::Field("ms".to_owned(), self.expr(crate::syntax::arg_expr(delay))?)]);
          return Ok(Some(Stmt::Act { action: snapfire_fsr_ir::host::Act::Timer.name().to_owned(), input }));
        }
        if let js::Expression::ArrowFunctionExpression(arrow) = crate::meaning::bare(crate::syntax::arg_expr(callback)) {
          let ms = self.expr(crate::syntax::arg_expr(delay))?;
          let (event, carry) = self.continuation(call.span, None, |this| match crate::syntax::arrow_body_of(arrow) {
            crate::syntax::ArrowBody::Block(b) => this.async_stmts(&b.body),
            crate::syntax::ArrowBody::Expr(e) => {
          let b = this.build();
          this.async_stmts(&[b.expr_stmt(b.copy(e))])
        }
          })?;
          let input = Expr::Object(vec![Entry::Field("event".to_owned(), Expr::lit_str(event)), Entry::Field("ms".to_owned(), ms), Entry::Field("repeats".to_owned(), Expr::Lit(Lit::Bool(false))), Entry::Field("carry".to_owned(), carry)]);
          return Ok(Some(Stmt::Act { action: snapfire_fsr_ir::host::Act::Timer.name().to_owned(), input }));
        }
      }
    }
    Ok(None)
  }
}

/// The act that settles the promise `done`: fulfilled with `value` when `ok`, rejected with it otherwise.
fn settles(done: &Expr, ok: bool, value: Expr) -> Stmt {
  Stmt::Act { action: snapfire_fsr_ir::host::Act::Settle.name().to_owned(), input: Expr::Object(vec![Entry::Field("settle".to_owned(), Expr::Object(vec![Entry::Field(snapfire_fsr_ir::host::SETTLES.to_owned(), done.clone()), Entry::Field("ok".to_owned(), Expr::Lit(Lit::Bool(ok)))])), Entry::Field("value".to_owned(), value)]) }
}
