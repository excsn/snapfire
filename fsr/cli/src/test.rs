//! `fsr test`: every `*.test.ts` under the app, lowered and replayed through
//! the interpreter against the mocked context each test builds. The loader or
//! action under test is lowered the way the build lowers it. A mock's service
//! methods are lambdas or mock functions behind a transport under the app's
//! contract, which checks both what a mock is asked and what it answers, so a
//! mock that lies about the world fails with the method's name.

use std::collections::{HashMap, VecDeque};
use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use snapfire_fsr_core::context::{mock_request_fields, Access, BodyKind, ContextField, RequestField, Written};
use snapfire_fsr_core::testing::{AnyOf, ExpectHelper, TraceField};
use snapfire_fsr_core::{Params, Value, ValueMap};
use snapfire_fsr_ir::ast::Consts;
use snapfire_fsr_ir::ast::Stmt;
use snapfire_fsr_ir::{Body, Expr, Fail, Interpreter};
use snapfire_fsr_lower::testing::{lower_tests, Answer, Assertion, Binding, CallMatcher, Matcher, Mock, Mode, Pattern, Step, Subject, Target, TestCase, TestFile, ValueMatcher, CTX_MARK, EXPECT_MARK};
use snapfire_fsr_plan::Manifest;
use snapfire_fsr_runtime::{FailureKind, Identity, RequestCtx, ServiceError, SessionCell};
use snapfire_fsr_service::{Call, Contract, Services, Transport};

use crate::{BuildError, Options};

/// How one test ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
  Passed,
  Failed(String),
  /// `skip` or left out by an `only` elsewhere in its file.
  Skipped,
  Todo,
}

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Summary {
  pub passed: usize,
  pub failed: usize,
  pub skipped: usize,
  pub todo: usize,
  pub lines: Vec<String>,
}

impl Summary {
  /// Counts `outcome` and writes its line.
  pub fn record(&mut self, file: &str, name: &str, outcome: Outcome) {
    match outcome {
      Outcome::Passed => {
        self.passed += 1;
        self.lines.push(format!("test {file}: {name} ... ok"));
      }
      Outcome::Failed(failure) => {
        self.failed += 1;
        self.lines.push(format!("test {file}: {name} ... FAILED\n{failure}"));
      }
      Outcome::Skipped => {
        self.skipped += 1;
        self.lines.push(format!("test {file}: {name} ... skipped"));
      }
      Outcome::Todo => {
        self.todo += 1;
        self.lines.push(format!("test {file}: {name} ... todo"));
      }
    }
  }
}

impl fmt::Display for Summary {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    for line in &self.lines {
      writeln!(f, "{line}")?;
    }
    write!(f, "\ntest result: {}. {} passed; {} failed", if self.failed == 0 { "ok" } else { "FAILED" }, self.passed, self.failed)?;
    if self.skipped > 0 {
      write!(f, "; {} skipped", self.skipped)?;
    }
    if self.todo > 0 {
      write!(f, "; {} todo", self.todo)?;
    }
    writeln!(f)
  }
}

/// Runs every test file under `app` whose name matches `filter`, when given,
/// after typechecking the application with its tests when `typecheck` is
/// enabled: the runner lowers a spec rather than compiling it, so a type
/// error in one would otherwise pass. Declarations the application lacks are
/// fetched first. The generated types and the configuration the checker reads
/// are this build's, as `fsr check` writes them.
pub fn run(app: &Path, options: &Options, typecheck: &crate::typecheck::Typecheck, filter: Option<&str>) -> Result<Summary, BuildError> {
  snapfire_fsr_ir::intl_data::IntlData::uninstall();
  // The specs run in an engine whose JavaScript stack is sized for a thread of this native stack, whatever thread calls this.
  std::thread::scope(|scope| {
    std::thread::Builder::new()
      .name("fsr-test".to_owned())
      .stack_size(snapfire_fsr_engine::NATIVE_STACK)
      .spawn_scoped(scope, || run_here(app, options, typecheck, filter))
      .map_err(|e| BuildError::Dev(format!("starting the test thread: {e}")))?
      .join()
      .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
  })
}

/// The Cargo project beside `app`: the directory above it when that holds a `Cargo.toml`, the crate `fsr dev` builds the app's binary from.
pub fn rust_project(app: &Path) -> Option<PathBuf> {
  let parent = app.parent()?;
  let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
  parent.join("Cargo.toml").is_file().then(|| parent.to_path_buf())
}

/// How the Rust half of `fsr test` ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustRun {
  /// `cargo nextest run` or `cargo test`.
  pub runner: &'static str,
  pub passed: bool,
}

/// Runs the tests of the crate at `project` with `cargo nextest run` when cargo-nextest is installed and `cargo test` otherwise. The runner writes to this process's output. `filter` is passed as its test-name filter; under nextest a filter that matches no Rust test passes, since it may name only specs.
pub fn run_rust(project: &Path, filter: Option<&str>) -> Result<RustRun, BuildError> {
  let nextest = std::process::Command::new("cargo")
    .args(["nextest", "--version"])
    .current_dir(project)
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null())
    .status()
    .is_ok_and(|status| status.success());
  let mut command = std::process::Command::new("cargo");
  let runner = if nextest {
    command.args(["nextest", "run", "--no-tests=warn"]);
    "cargo nextest run"
  } else {
    command.arg("test");
    "cargo test"
  };
  command.args(filter).current_dir(project);
  let status = command.status().map_err(|e| BuildError::Dev(format!("running {runner} in {}: {e}", project.display())))?;
  Ok(RustRun { runner, passed: status.success() })
}

fn run_here(app: &Path, options: &Options, typecheck: &crate::typecheck::Typecheck, filter: Option<&str>) -> Result<Summary, BuildError> {
  let fetched = typecheck.enabled.then(|| crate::types::fetch_missing_from(app, crate::types::NPM_REGISTRY));
  let mut plugins = crate::plugins::Plugins::new();
  let built = crate::build_with(app, options, &mut plugins)?;
  if typecheck.enabled {
    if !built.missing_declarations.is_empty() {
      let failure = match &fetched {
        Some(Err(e)) => format!(" ({e})"),
        _ => String::new(),
      };
      return Err(BuildError::Types(format!("no declarations for {}; run `fsr types`{failure}", built.missing_declarations.join(", "))));
    }
    crate::write_checked(app, &built)?;
    if let Some(checked) = crate::typecheck::run(app, typecheck)?.filter(|checked| checked.errors() > 0) {
      let lines: Vec<String> = checked.diagnostics.iter().map(|d| d.to_string()).collect();
      return Err(BuildError::Typecheck(format!("{}\n{}", checked.row(), lines.join("\n"))));
    }
  }
  let contract = Arc::new(built.contract.clone());
  let files = crate::test_files(app, |name| name.ends_with(crate::BODY_TEST_ENDING))?;
  let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| BuildError::Dev(format!("runtime: {e}")))?;
  let mut summary = Summary::default();
  let extensions = {
    let mut extensions = snapfire_fsr_ir::Extensions::standard();
    extensions.register("content.collection", snapfire_fsr_ir::Reach::Body, crate::collections_beside(app));
    Arc::new(extensions)
  };
  for path in files {
    let rel = path.strip_prefix(app).unwrap_or(&path).to_string_lossy().replace('\\', "/");
    let source = std::fs::read_to_string(&path).map_err(|e| BuildError::Io(path.clone(), e))?;
    let file = lower_tests(&rel, &source)?;
    let mut targets = Targets {
      manifest: Arc::new(built.manifest.clone()),
      prefix: options.site.as_ref().map(|site| site.prefix()).unwrap_or_default(),
      consts: Some(Arc::new(built.manifest.consts.clone())),
      files: crate::file_roots(app),
      extensions: extensions.clone(),
      bodies: HashMap::new(),
    };
    let mut entered: Vec<Entered<'_>> = Vec::new();
    let chosen = |name: &str| !filter.is_some_and(|f| !name.contains(f) && !rel.contains(f));
    for case in &file.tests {
      let written = file.full_name(case);
      match case.mode {
        Mode::Skip | Mode::Todo => {
          if chosen(&written) {
            summary.record(&rel, &written, if case.mode == Mode::Skip { Outcome::Skipped } else { Outcome::Todo });
          }
          continue;
        }
        Mode::Run => {}
      }
      let expansions = match runtime.block_on(expansions(&file, case, &contract, &targets)) {
        Ok(expansions) => expansions,
        Err(failure) => {
          if chosen(&written) {
            summary.record(&rel, &written, Outcome::Failed(failure));
          }
          continue;
        }
      };
      for expansion in expansions {
        if !chosen(&expansion.name) {
          continue;
        }
        let outcome = runtime.block_on(run_case(&file, case, &expansion, &mut targets, &contract, &mut entered));
        summary.record(&rel, &expansion.name, outcome);
      }
    }
    for (name, failure) in runtime.block_on(finish(&file, &mut targets, &entered)) {
      summary.record(&rel, &name, Outcome::Failed(failure));
    }
  }
  crate::spec::run(app, &built, &contract, filter, &runtime, &mut summary, &mut plugins)?;
  Ok(summary)
}

/// The bodies a file's tests run: the ones the build lowered, so an import the
/// build follows is followed here too. A site's manifest carries its prefix on
/// every module, which the lookup strips.
struct Targets {
  manifest: Arc<Manifest>,
  prefix: String,
  consts: Option<Arc<Consts>>,
  /// The roots `file` reaches, the host's when a configuration sits beside the application.
  files: Option<Arc<snapfire_fsr_core::ext::FileRoots>>,
  /// The standard library with `content.collection` over what the mounted sites published.
  extensions: Arc<snapfire_fsr_ir::Extensions>,
  /// Each body a test has run, by its module and export.
  bodies: HashMap<String, Arc<Body>>,
}

impl Targets {
  fn module_is(&self, module: Option<&str>, file: &str) -> bool {
    module.map(|m| m.strip_prefix(&self.prefix).unwrap_or(m)) == Some(file)
  }

  fn source(&self, file: &str) -> Result<&snapfire_fsr_plan::SourceEntry, String> {
    self.manifest.sources.iter().find(|s| self.module_is(s.module.as_deref(), file)).ok_or_else(|| format!("{file}: not a loader the build lowered"))
  }

  fn body(&mut self, target: &Target) -> Result<Arc<Body>, String> {
    let Target { kind, file, export } = target;
    let key = format!("{file}#{export}");
    if let Some(body) = self.bodies.get(&key) {
      return Ok(body.clone());
    }
    let missing = || format!("{file} exports no `{export}` the build lowered");
    let lowered = match kind {
      BodyKind::Loader => {
        let source = self.source(file)?;
        let late = crate::compile::late_sources(&source.id);
        let parts: Vec<Body> = self.manifest.sources.iter().filter(|part| part.id.starts_with(&late)).filter_map(|part| part.body.clone()).collect();
        match (source.body.clone(), parts.is_empty()) {
          (Some(body), false) => Some(vec![Stmt::Return(Expr::Object(std::iter::once(body).chain(parts).map(|part| snapfire_fsr_ir::ast::Entry::Spread(Expr::Block(part))).collect()))]),
          (body, _) => body,
        }
      }
      BodyKind::Meta => self.source(file)?.meta.clone(),
      BodyKind::Store => self.source(file)?.store.clone(),
      BodyKind::Defaults => self.source(file)?.defaults.clone(),
      BodyKind::Paths => self.source(file)?.paths.clone(),
      BodyKind::Middleware => self.manifest.middleware.clone(),
      BodyKind::Handler => self.manifest.handlers.iter().find(|h| self.module_is(h.module.as_deref(), file) && h.method.eq_ignore_ascii_case(export)).and_then(|h| h.body.clone()),
      BodyKind::Action => self.manifest.actions.iter().find(|a| self.module_is(a.module.as_deref(), file) && a.export.as_deref() == Some(export.as_str())).and_then(|a| a.body.clone()),
      BodyKind::Theme | BodyKind::Images => return Err(format!("{file}: a test does not run {}", kind.label())),
    };
    let body = Arc::new(lowered.ok_or_else(missing)?);
    self.bodies.insert(key, body.clone());
    Ok(body)
  }
}

/// Refuses a stub for `service.method` when the contract, with its services named as calls name them, does not declare it.
pub(crate) fn undeclared(contract: &Contract, service: &str, method: &str) -> Result<(), String> {
  if contract.services.iter().any(|(name, declared)| crate::unprefixed(name) == service && declared.methods.contains_key(method)) {
    return Ok(());
  }
  Err(format!("services: the test mocks `{service}.{method}`, which the contract does not declare"))
}

/// What a mock function answers, resolved when the answer was given.
#[derive(Debug, Clone)]
enum Resolved {
  Returns(Value),
  Calls(Expr),
  Fails(Value),
}

/// `lambda` applied to a call's arguments over `scope`, the test's bindings as they stand when the run that made the call started.
async fn apply_stub(interpreter: &Interpreter, lambda: &Expr, scope: Vec<(String, Value)>, args: Value) -> Result<Value, Fail> {
  let call = Expr::ApplyOf(Box::new(lambda.clone()), Box::new(Expr::Folded(Value::seq(vec![args]))));
  interpreter.evaluate(&call, scope).await
}

/// A mock function: what it answers and what it has been called with.
#[derive(Debug, Default)]
struct MockFn {
  answer: Option<Resolved>,
  once: VecDeque<Resolved>,
  calls: Vec<Value>,
  results: Vec<Result<Value, String>>,
}

/// Every mock function a run knows, by name, shared with the transports that answer through them.
type Fns = Arc<Mutex<HashMap<String, MockFn>>>;

enum Method {
  Lambda(Expr),
  Value(Value),
  Fn(String),
}

/// A mocked service layer: each method a lambda or a mock function, every call recorded.
struct LambdaTransport {
  methods: HashMap<String, Method>,
  calls: Mutex<Vec<Value>>,
  interpreter: Interpreter,
  fns: Fns,
  /// The test's bindings, set as each run against this ctx starts.
  scope: Mutex<Vec<(String, Value)>>,
}

impl Transport for LambdaTransport {
  fn call(&self, call: Call) -> BoxFuture<'static, Result<Value, ServiceError>> {
    let mut call = call;
    call.service = crate::unprefixed(&call.service).to_owned();
    let path = format!("{}.{}", call.service, call.method);
    let mut record = ValueMap::default();
    record.insert("service".to_owned(), Value::str(call.service.clone()));
    record.insert("method".to_owned(), Value::str(call.method.clone()));
    record.insert("args".to_owned(), Value::Map(call.args.clone()));
    self.calls.lock().push(Value::Map(record));
    let interpreter = self.interpreter.clone();
    let args = Value::Map(call.args);
    let (service, method) = (call.service, call.method);
    match self.methods.get(&path) {
      None => {
        let error = ServiceError::new(FailureKind::Unavailable, &service, &method, format!("the test mocks no `{path}`"));
        Box::pin(async move { Err(error) })
      }
      Some(Method::Value(value)) => {
        let value = value.clone();
        Box::pin(async move { Ok(value) })
      }
      Some(Method::Lambda(lambda)) => {
        let (lambda, scope) = (lambda.clone(), self.scope.lock().clone());
        Box::pin(async move { apply_stub(&interpreter, &lambda, scope, args).await.map_err(|fail| ServiceError::new(fail.kind, &service, &method, format!("the mock failed: {}", fail.message))) })
      }
      Some(Method::Fn(name)) => {
        let fns = self.fns.clone();
        let name = name.clone();
        let scope = self.scope.lock().clone();
        let answer = {
          let mut table = fns.lock();
          table.get_mut(&name).map(|mock| {
            mock.calls.push(args.clone());
            mock.once.pop_front().or_else(|| mock.answer.clone())
          })
        };
        Box::pin(async move {
          let Some(answer) = answer else {
            return Err(ServiceError::new(FailureKind::Unavailable, &service, &method, format!("`{name}` is not a mock function the test declared")));
          };
          let result = match answer {
            None => Ok(Value::Null),
            Some(Resolved::Returns(value)) => Ok(value),
            Some(Resolved::Calls(lambda)) => apply_stub(&interpreter, &lambda, scope, args).await.map_err(|fail| ServiceError::new(fail.kind, &service, &method, format!("the mock failed: {}", fail.message))),
            Some(Resolved::Fails(value)) => Err(failure_of(&value, &service, &method)),
          };
          if let Some(mock) = fns.lock().get_mut(&name) {
            mock.results.push(result.as_ref().map(Clone::clone).map_err(|e| e.to_string()));
          }
          result
        })
      }
    }
  }
}

/// The service failure `mockRejectedValue(value)` stands for: `{ kind, message }` names its kind; anything else is an internal failure saying what it was.
fn failure_of(value: &Value, service: &str, method: &str) -> ServiceError {
  let (kind, message) = match value {
    Value::Map(map) => (map.get("kind").and_then(text).and_then(|k| kind_of(&k)), map.get("message").and_then(text).unwrap_or_else(|| show(value))),
    Value::Str(message) => (None, message.to_string()),
    other => (None, show(other)),
  };
  ServiceError::new(kind.unwrap_or(FailureKind::Internal), service, method, message)
}

fn kind_of(kind: &str) -> Option<FailureKind> {
  FailureKind::from_name(kind)
}

/// One `ctx(...)`: the request it stands for and what the test reads back.
#[derive(Clone)]
struct MockCtx {
  /// The name the test bound the context to, which its value carries under [`CTX_MARK`].
  name: String,
  ctx: RequestCtx,
  /// Each value a kind of body is given from the context, under the name its row gives it.
  held: Vec<(String, Value)>,
  transport: Arc<LambdaTransport>,
  written: Vec<String>,
  extended: Option<u64>,
  /// The path the last run redirected to.
  redirect: Option<String>,
  /// The requests a middleware handed `next`, each as its path and query; `next` answers each with a 200 and no body.
  next: Arc<parking_lot::Mutex<Vec<String>>>,
  /// `c.now`, read once when the context is made, so a copy of `c` taken before a run still agrees with it after.
  now: Option<Value>,
}

impl MockCtx {
  /// `c` as the test's expressions see it, refreshed after every run: every context field that is a value on its own as the interpreter reads it, `session` and `config` whole, the values the context holds for a body and the trace.
  async fn value(&self, interpreter: &Interpreter) -> Value {
    let (session, _) = self.ctx.session.snapshot();
    let notice = session.get(snapfire_fsr_runtime::NOTICE_KEY).cloned().unwrap_or(Value::Null);
    let whole: Vec<_> = ContextField::ALL.iter().filter_map(|field| Expr::of_context(*field).map(|read| (field.name(), read))).collect();
    let mut map = match interpreter.run(&vec![Stmt::Return(Expr::object(whole))], &self.ctx, None).await.map(|outcome| outcome.value) {
      Ok(Value::Map(read)) => read,
      _ => ValueMap::default(),
    };
    for field in ContextField::ALL.iter().filter(|field| field.access() == Access::Key) {
      let held = match field {
        ContextField::Session => Value::Map(session.clone()),
        ContextField::Config => Value::Map(self.ctx.config.clone()),
        other => unreachable!("`{}` is read by key and a test's context does not fill it", other.name()),
      };
      map.insert(field.name().to_owned(), held);
    }
    for extra in BodyKind::mocked() {
      map.insert(extra.name.to_owned(), self.held(extra.name).cloned().unwrap_or(Value::Null));
    }
    let mut trace = ValueMap::default();
    for field in TraceField::ALL {
      let seen = match field {
        TraceField::Calls => Value::seq(self.transport.calls.lock().clone()),
        TraceField::Session => {
          let mut session = ValueMap::default();
          session.insert("written".to_owned(), Value::Seq(self.written.iter().map(Value::str).collect()));
          session.insert("extended".to_owned(), self.extended.map(Value::int).unwrap_or(Value::Null));
          Value::Map(session)
        }
        TraceField::Redirect => self.redirect.clone().map(Value::str).unwrap_or(Value::Null),
        TraceField::Notice => notice.clone(),
        TraceField::Next => Value::seq(self.next.lock().iter().map(Value::str).collect::<Vec<_>>()),
        TraceField::Headers => Value::seq(self.ctx.exchange.added().iter().filter(|reply| matches!(reply, snapfire_fsr_runtime::Reply::Header { .. })).map(snapfire_fsr_runtime::Reply::value).collect::<Vec<_>>()),
        TraceField::Cookies => Value::seq(self.ctx.exchange.added().iter().filter(|reply| matches!(reply, snapfire_fsr_runtime::Reply::Cookie(_))).map(snapfire_fsr_runtime::Reply::value).collect::<Vec<_>>()),
      };
      trace.insert(field.name().to_owned(), seen);
    }
    map.insert("trace".to_owned(), Value::Map(trace));
    map.insert(CTX_MARK.to_owned(), Value::str(self.name.clone()));
    if let Some(now) = &self.now {
      map.insert(ContextField::Now.name().to_owned(), now.clone());
    }
    Value::Map(map)
  }

  /// The value the context holds under `name` for a body.
  fn held(&self, name: &str) -> Option<&Value> {
    self.held.iter().find(|(held, _)| held == name).map(|(_, value)| value)
  }
}

/// What a test has bound so far: its values, its contexts and its mock functions.
#[derive(Clone)]
struct Run<'a> {
  interpreter: Interpreter,
  contract: &'a Arc<Contract>,
  scope: Vec<(String, Value)>,
  mocks: HashMap<String, MockCtx>,
  fns: Fns,
}

impl<'a> Run<'a> {
  fn new(contract: &'a Arc<Contract>, targets: &Targets) -> Self {
    Self { interpreter: Interpreter::default().with_consts(targets.consts.clone()).with_files(targets.files.clone()).with_types(Some(snapfire_fsr_service::type_checks(contract.clone()))).with_extensions(targets.extensions.clone()), contract, scope: Vec::new(), mocks: HashMap::new(), fns: Arc::new(Mutex::new(HashMap::new())) }
  }

  async fn eval(&self, expr: &Expr) -> Result<Value, Fail> {
    self.interpreter.evaluate(expr, self.scope.clone()).await
  }

  async fn value(&self, expr: &Expr) -> Result<Value, String> {
    self.eval(expr).await.map_err(|f| f.message)
  }

  fn bind(&mut self, name: &str, value: Value) {
    if let Some(slot) = self.scope.iter_mut().find(|(n, _)| n == name) {
      slot.1 = value;
    } else {
      self.scope.push((name.to_owned(), value));
    }
  }

  async fn resolve(&self, answer: &Answer) -> Result<Resolved, String> {
    Ok(match answer {
      Answer::Returns(expr) => Resolved::Returns(self.value(expr).await?),
      Answer::Calls(lambda) => Resolved::Calls(lambda.clone()),
      Answer::Fails(expr) => Resolved::Fails(self.value(expr).await?),
    })
  }

  async fn mock(&mut self, name: &str, mock: &Mock) -> Result<(), String> {
    let mut session = ValueMap::default();
    for (key, expr) in &mock.session {
      session.insert(key.clone(), self.eval(expr).await.map_err(|f| format!("session.{key}: {}", f.message))?);
    }
    let identity = match &mock.identity {
      Some(expr) => match self.eval(expr).await.map_err(|f| format!("identity: {}", f.message))? {
        Value::Map(map) => {
          let subject = match map.get(Identity::SUBJECT) {
            Some(Value::Str(s)) => s.to_string(),
            _ => return Err("identity.subject must be a string".to_owned()),
          };
          let claims = match map.get(Identity::CLAIMS) {
            Some(Value::Map(claims)) => claims.clone(),
            None => ValueMap::default(),
            _ => return Err("identity.claims must be an object".to_owned()),
          };
          Some(Identity::new(subject, claims))
        }
        _ => return Err("identity must be an object".to_owned()),
      },
      None => None,
    };
    let stubbed = mock.services.iter().chain(&mock.values).map(|(s, m, _)| (s, m)).chain(mock.mock_fns.iter().map(|(s, m, _)| (s, m)));
    for (service, method) in stubbed {
      undeclared(self.contract, service, method)?;
    }
    let mut methods = HashMap::new();
    for (service, method, lambda) in &mock.services {
      methods.insert(format!("{service}.{method}"), Method::Lambda(lambda.clone()));
    }
    for (service, method, value) in &mock.values {
      let value = self.eval(value).await.map_err(|f| format!("services.{service}.{method}: {}", f.message))?;
      methods.insert(format!("{service}.{method}"), Method::Value(value));
    }
    for (service, method, fn_name) in &mock.mock_fns {
      methods.insert(format!("{service}.{method}"), Method::Fn(fn_name.clone()));
    }
    let transport = Arc::new(LambdaTransport { methods, calls: Mutex::new(Vec::new()), interpreter: self.interpreter.clone(), fns: self.fns.clone(), scope: Mutex::new(self.scope.clone()) });
    let services = Services::builder().contract((**self.contract).clone()).default_transport(transport.clone()).build();
    let handle = services.bind(identity.clone(), Arc::new(snapfire_fsr_service::NoCredentials));
    let params = self.params(&mock.params, "params").await?;
    let query = self.params(&mock.query, "query").await?;
    let mut held = Vec::new();
    for (key, expr) in &mock.held {
      let value = self.eval(expr).await.map_err(|f| format!("{key}: {}", f.message))?;
      held.push((key.clone(), if key == "request" { request_line(&value)? } else { value }));
    }
    let locale = match &mock.locale {
      Some(expr) => match self.eval(expr).await.map_err(|f| format!("locale: {}", f.message))? {
        Value::Str(tag) => snapfire_fsr_runtime::Locale::new(tag, false),
        other => return Err(format!("locale must be a string, got {}", show(&other))),
      },
      None => snapfire_fsr_runtime::Locale::new(snapfire_fsr_core::context::DEFAULT_LOCALE, true),
    };
    let locales = match &mock.locales {
      Some(expr) => match self.eval(expr).await.map_err(|f| format!("locales: {}", f.message))? {
        Value::Seq(tags) => tags.iter().map(|tag| match tag {
          Value::Str(tag) => Ok(tag.to_string()),
          other => Err(format!("locales must be strings, got {}", show(other))),
        }).collect::<Result<Vec<_>, _>>()?,
        other => return Err(format!("locales must be an array of strings, got {}", show(&other))),
      },
      None => vec![locale.tag.clone()],
    };
    let path = match &mock.path {
      Some(expr) => match self.eval(expr).await.map_err(|f| format!("path: {}", f.message))? {
        Value::Str(path) => path.to_string(),
        other => return Err(format!("path must be a string, got {}", show(&other))),
      },
      None => String::new(),
    };
    let host = match &mock.host {
      Some(expr) => match self.eval(expr).await.map_err(|f| format!("host: {}", f.message))? {
        Value::Str(host) => Some(host.to_string()),
        Value::Null => None,
        other => return Err(format!("host must be a string, got {}", show(&other))),
      },
      None => None,
    };
    let origin = match &mock.origin {
      Some(expr) => match self.eval(expr).await.map_err(|f| format!("origin: {}", f.message))? {
        Value::Str(origin) => Some(origin.to_string()),
        Value::Null => None,
        other => return Err(format!("origin must be a string, got {}", show(&other))),
      },
      None => None,
    };
    let mut config = ValueMap::default();
    for (key, expr) in &mock.config {
      config.insert(key.clone(), self.eval(expr).await.map_err(|f| format!("config.{key}: {}", f.message))?);
    }
    let mut sent = Vec::new();
    for (name, expr) in &mock.headers {
      match self.eval(expr).await.map_err(|f| format!("headers.{name}: {}", f.message))? {
        Value::Str(value) => sent.push((name.clone(), value.to_string())),
        other => return Err(format!("headers.{name} must be a string, got {}", show(&other))),
      }
    }
    let mut cookies = Vec::new();
    for (name, expr) in &mock.cookies {
      match self.eval(expr).await.map_err(|f| format!("cookies.{name}: {}", f.message))? {
        Value::Str(value) => cookies.push(format!("{name}={value}")),
        other => return Err(format!("cookies.{name} must be a string, got {}", show(&other))),
      }
    }
    if !cookies.is_empty() {
      sent.push(("cookie".to_owned(), cookies.join("; ")));
    }
    let exchange = snapfire_fsr_runtime::Exchange::new(sent);
    let mut ctx = RequestCtx::of(snapfire_fsr_runtime::Request { params, query, path, session: SessionCell::new(session, identity), locale, locales, host, origin, config, services: handle, natives: Default::default(), exchange });
    let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let requested = match held.iter().find(|(key, _)| key == "request").map(|(_, value)| value) {
      Some(Value::Map(request)) => {
        let field = |field: RequestField| request.get(field.name()).and_then(text).unwrap_or_default();
        Some((field(RequestField::Path), field(RequestField::Search).trim_start_matches('?').to_owned()))
      }
      _ => None,
    };
    let (at, at_query) = if ctx.path.is_empty() { requested.unwrap_or_default() } else { (ctx.path.clone(), String::new()) };
    let record = asked.clone();
    ctx.next = Some(snapfire_fsr_runtime::NextHandle::new(move |request| {
      let answered = snapfire_fsr_runtime::Target::of(&request, &at, &at_query).map(|target| {
        record.lock().push(if target.query.is_empty() { target.path } else { format!("{}?{}", target.path, target.query) });
        let mut head = snapfire_fsr_runtime::HttpResponse::new(200);
        head.downstream = Some(0);
        head.to_value()
      });
      Box::pin(async move { answered })
    }));
    let mut mock = MockCtx { name: name.to_owned(), ctx, held, transport, written: Vec::new(), extended: None, redirect: None, next: asked, now: None };
    let value = mock.value(&self.interpreter).await;
    mock.now = match &value {
      Value::Map(made) => made.get(ContextField::Now.name()).cloned(),
      _ => None,
    };
    self.bind(name, value);
    self.mocks.insert(name.to_owned(), mock);
    Ok(())
  }

  async fn params(&self, entries: &[(String, Expr)], what: &str) -> Result<Params, String> {
    let mut out = Params::new();
    for (key, expr) in entries {
      match self.eval(expr).await.map_err(|f| format!("{what}.{key}: {}", f.message))? {
        Value::Str(s) => {
          out.insert(key.to_string(), s.to_string());
        }
        other => return Err(format!("{what}.{key} must be a string, got {}", show(&other))),
      }
    }
    Ok(out)
  }

  /// What a call passed a body of `target`'s kind: the name of the `ctx(...)` it runs against, empty for none, and the value written beside it, as `meta({ ...c, data })` writes `data`. The context is the one whose mark the value carries, so a literal, a name and what a helper returned are read alike. A field that differs from the context's own is refused: the body reads the context and would never see it.
  async fn passed(&self, target: &Target, arg: Option<Value>) -> Result<(String, Option<Value>), String> {
    let beside = target.kind.extra().filter(|extra| !extra.mocked).map(|extra| extra.name);
    let Some(arg) = arg else { return Ok((String::new(), None)) };
    let takes = match beside {
      Some(name) => format!("`{{ ...c, {name} }}` with `c` the `ctx(...)` it runs against"),
      None => "the `ctx(...)` it runs against".to_owned(),
    };
    let Value::Map(fields) = &arg else { return Err(format!("{} was passed {}; it takes {takes}", describe(target), show(&arg))) };
    let written = beside.and_then(|name| fields.get(name).cloned());
    let Some(Value::Str(ctx_name)) = fields.get(CTX_MARK) else {
      return match (beside, fields.iter().map(|(key, _)| key.as_str()).find(|key| Some(*key) != beside)) {
        (Some(_), None) => Ok((String::new(), written)),
        (Some(_), Some(other)) => Err(format!("{} was passed `{other}` with no `ctx(...)`; it takes {takes}, which carries every other field", describe(target))),
        (None, _) => Err(format!("{} was passed {}; it takes {takes}", describe(target), show(&arg))),
      };
    };
    let mock = self.mocks.get(ctx_name.as_ref()).ok_or_else(|| format!("`{ctx_name}` is not a ctx"))?;
    let Value::Map(own) = mock.value(&self.interpreter).await else { unreachable!("a context is an object") };
    for (key, value) in fields.iter() {
      if key == CTX_MARK || key == "trace" || Some(key.as_str()) == beside {
        continue;
      }
      match own.get(key) {
        Some(held) if same(held, value) => {}
        Some(held) => return Err(format!("{} was passed `{key}` as {}, where its `ctx(...)` holds {}; a body reads its context, so another `ctx(...)` carries another value", describe(target), show(value), show(held))),
        None => return Err(format!("{} was passed `{key}`, which is no field of a context; it takes {takes}", describe(target))),
      }
    }
    Ok((ctx_name.to_string(), written))
  }

  /// Runs `body`, a body of `target`'s kind, with the argument the call passed it. No argument runs under an empty context.
  async fn run(&mut self, body: &Body, target: &Target, arg: Option<Value>) -> Result<Result<Value, Fail>, String> {
    let (ctx_name, written) = self.passed(target, arg).await?;
    let ctx_name = ctx_name.as_str();
    if ctx_name.is_empty() && !self.mocks.contains_key("") {
      self.mock("", &Mock::default()).await?;
    }
    let mock = self.mocks.get_mut(ctx_name).ok_or_else(|| format!("`{ctx_name}` is not a ctx"))?;
    let input = match target.kind.extra() {
      None => None,
      Some(extra) if !extra.mocked => written,
      Some(extra) => match (mock.held(extra.name), extra.param) {
        (Some(held), _) => Some(held.clone()),
        (None, Some(_)) => None,
        (None, None) => return Err(format!("{} takes `{}` and the `ctx(...)` it runs against sets none", describe(target), extra.name)),
      },
    };
    *mock.transport.scope.lock() = self.scope.clone();
    let outcome = self.interpreter.run(body, &mock.ctx, input).await;
    for work in mock.ctx.after.take() {
      work.await;
    }
    let result = match outcome {
      Ok(outcome) => {
        mock.written = outcome.written;
        mock.extended = outcome.extended;
        mock.redirect = outcome.redirected;
        Ok(outcome.value)
      }
      Err(fail) => Err(fail),
    };
    let value = mock.value(&self.interpreter).await;
    self.bind(ctx_name, value);
    Ok(result)
  }
}

/// A block's state after its `beforeAll` hooks, for one row of each `each`
/// around it: what every test under it starts from.
struct Entered<'c> {
  block: usize,
  rows: Vec<Option<usize>>,
  run: Run<'c>,
  failure: Option<String>,
}

/// One run of a test: a row of every `each` table around and on it, what
/// those rows bind at each level (the file's first) and the name it reads as.
struct Expansion {
  name: String,
  rows: Vec<Option<usize>>,
  bindings: Vec<Vec<(String, Value)>>,
}

async fn expansions(file: &TestFile, case: &TestCase, contract: &Arc<Contract>, targets: &Targets) -> Result<Vec<Expansion>, String> {
  let chain = file.chain(case.block);
  let run = Run::new(contract, targets);
  let mut combos = vec![Expansion { name: String::new(), rows: Vec::new(), bindings: Vec::new() }];
  for level in 0..=chain.len() {
    let (label, each) = match chain.get(level) {
      Some(&block) => (file.blocks[block].name.as_str(), file.blocks[block].each.as_ref()),
      None => (case.name.as_str(), case.each.as_ref()),
    };
    let options: Vec<(Option<usize>, Vec<Value>, Vec<(String, Value)>)> = match each {
      None => vec![(None, Vec::new(), Vec::new())],
      Some(each) => {
        let table = run.value(&each.table).await.map_err(|m| format!("  the table of `{label}`: {m}"))?;
        let Value::Seq(rows) = &table else {
          return Err(format!("  the table of `{label}` is {}, not an array of rows", show(&table)));
        };
        if rows.is_empty() {
          return Err(format!("  the table of `{label}` has no rows"));
        }
        let mut out = Vec::new();
        for (i, row) in rows.iter().enumerate() {
          let args = args_of(row);
          let bindings = bind_row(&each.params, &args).map_err(|m| format!("  row {i} of `{label}`: {m}"))?;
          out.push((Some(i), args, bindings));
        }
        out
      }
    };
    let mut next = Vec::new();
    for combo in &combos {
      for (row, args, bindings) in &options {
        let mut name = combo.name.clone();
        if !label.is_empty() {
          if !name.is_empty() {
            name.push_str(" > ");
          }
          name.push_str(&match row {
            Some(i) => titled(label, args, *i),
            None => label.to_owned(),
          });
        }
        let mut rows = combo.rows.clone();
        rows.push(*row);
        let mut all = combo.bindings.clone();
        all.push(bindings.clone());
        next.push(Expansion { name, rows, bindings: all });
      }
    }
    combos = next;
  }
  Ok(combos)
}

fn args_of(row: &Value) -> Vec<Value> {
  match row {
    Value::Seq(items) => items.iter().cloned().collect(),
    other => vec![other.clone()],
  }
}

fn bind_row(params: &[Binding], args: &[Value]) -> Result<Vec<(String, Value)>, String> {
  let mut out = Vec::new();
  for (i, param) in params.iter().enumerate() {
    let value = args.get(i).cloned().unwrap_or(Value::Null);
    match param {
      Binding::Name(name) => out.push((name.clone(), value)),
      Binding::Fields(fields) => {
        let Value::Map(map) = &value else {
          return Err(format!("{} is not an object to destructure", show(&value)));
        };
        for (field, local) in fields {
          out.push((local.clone(), map.get(field).cloned().unwrap_or(Value::Null)));
        }
      }
    }
  }
  Ok(out)
}

/// An `each` case's name: printf placeholders take the arguments in order,
/// `%#` is the row's index, `%$` its number and `$name` a field of a row
/// that is one object.
fn titled(name: &str, args: &[Value], index: usize) -> String {
  let mut out = String::new();
  let mut next = 0;
  let mut chars = name.chars().peekable();
  while let Some(c) = chars.next() {
    if c != '%' {
      out.push(c);
      continue;
    }
    match chars.peek().copied() {
      Some('%') => {
        chars.next();
        out.push('%');
      }
      Some('#') => {
        chars.next();
        out.push_str(&index.to_string());
      }
      Some('$') => {
        chars.next();
        out.push_str(&(index + 1).to_string());
      }
      Some(flag @ ('s' | 'd' | 'i' | 'f' | 'j' | 'o' | 'O' | 'p')) if next < args.len() => {
        chars.next();
        let value = &args[next];
        next += 1;
        out.push_str(&match (flag, value) {
          ('s', Value::Str(s)) => s.to_string(),
          ('d' | 'i', v) => number(v).map(|n| format!("{}", n.trunc() as i128)).unwrap_or_else(|| "NaN".to_owned()),
          ('f', v) => number(v).map(|n| n.to_string()).unwrap_or_else(|| "NaN".to_owned()),
          ('j', v) => snapfire_fsr_core::json::stringify(v, "", snapfire_fsr_core::json::Integers::Refuse).unwrap_or_else(|_| show(v)),
          (_, v) => show(v),
        });
      }
      _ => out.push('%'),
    }
  }
  if let [Value::Map(row)] = args {
    let mut filled = String::new();
    let mut rest = out.as_str();
    while let Some(at) = rest.find('$') {
      filled.push_str(&rest[..at]);
      let tail = &rest[at + 1..];
      let len = tail.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).unwrap_or(tail.len());
      let path = tail[..len].trim_end_matches('.');
      let mut found: Option<&Value> = None;
      for (i, key) in path.split('.').enumerate() {
        found = match (i, found) {
          (0, _) => row.get(key),
          (_, Some(Value::Map(map))) => map.get(key),
          _ => None,
        };
        if found.is_none() {
          break;
        }
      }
      match found {
        Some(Value::Str(s)) if !path.is_empty() => filled.push_str(s),
        Some(value) if !path.is_empty() => filled.push_str(&show(value)),
        _ => {
          filled.push('$');
          filled.push_str(path);
        }
      }
      rest = &tail[path.len()..];
    }
    filled.push_str(rest);
    out = filled;
  }
  out
}

async fn run_case<'c>(file: &TestFile, case: &TestCase, expansion: &Expansion, targets: &mut Targets, contract: &'c Arc<Contract>, entered: &mut Vec<Entered<'c>>) -> Outcome {
  let chain = file.chain(case.block);
  let mut base: Option<Run<'c>> = None;
  let mut failure: Option<String> = None;
  for (depth, &block) in chain.iter().enumerate() {
    let rows = expansion.rows[..=depth].to_vec();
    if let Some(held) = entered.iter().find(|e| e.block == block && e.rows == rows) {
      if failure.is_none() {
        failure = held.failure.clone();
      }
      base = Some(held.run.clone());
      continue;
    }
    let mut run = base.clone().unwrap_or_else(|| Run::new(contract, targets));
    for (name, value) in &expansion.bindings[depth] {
      run.bind(name, value.clone());
    }
    let mut failed = None;
    for (line, step) in &file.blocks[block].before_all {
      if let Err(message) = perform_at(&mut run, targets, *line, step).await {
        failed = Some(format!("  beforeAll failed\n{message}"));
        break;
      }
    }
    entered.push(Entered { block, rows, run: run.clone(), failure: failed.clone() });
    if failure.is_none() {
      failure = failed;
    }
    base = Some(run);
  }
  if let Some(failure) = failure {
    return Outcome::Failed(failure);
  }
  let mut run = base.unwrap_or_else(|| Run::new(contract, targets));
  for (name, value) in expansion.bindings.last().into_iter().flatten() {
    run.bind(name, value.clone());
  }
  let mut failed: Option<String> = None;
  'body: {
    for &block in &chain {
      for (line, step) in &file.blocks[block].before_each {
        if let Err(message) = perform_at(&mut run, targets, *line, step).await {
          failed = Some(message);
          break 'body;
        }
      }
    }
    for (line, step) in &case.steps {
      if let Err(message) = perform_at(&mut run, targets, *line, step).await {
        failed = Some(message);
        break 'body;
      }
    }
  }
  for &block in chain.iter().rev() {
    for (line, step) in &file.blocks[block].after_each {
      if let Err(message) = perform_at(&mut run, targets, *line, step).await {
        failed.get_or_insert(message);
        break;
      }
    }
  }
  match failed {
    None => Outcome::Passed,
    Some(message) => Outcome::Failed(message),
  }
}

/// Runs the `afterAll` hooks of every block a test entered, innermost first,
/// after the file's last test; each failure is named after its block.
async fn finish(file: &TestFile, targets: &mut Targets, entered: &[Entered<'_>]) -> Vec<(String, String)> {
  let mut out = Vec::new();
  for held in entered.iter().rev() {
    let block = &file.blocks[held.block];
    let mut run = held.run.clone();
    for (line, step) in &block.after_all {
      if let Err(message) = perform_at(&mut run, targets, *line, step).await {
        let place: Vec<&str> = file.chain(held.block).into_iter().map(|b| file.blocks[b].name.as_str()).filter(|n| !n.is_empty()).collect();
        out.push((if place.is_empty() { "afterAll".to_owned() } else { format!("{} > afterAll", place.join(" > ")) }, message));
        break;
      }
    }
  }
  out
}

async fn perform_at(run: &mut Run<'_>, targets: &mut Targets, line: usize, step: &Step) -> Result<(), String> {
  perform(run, targets, step).await.map_err(|message| format!("  line {line}: {message}"))
}

async fn perform(run: &mut Run<'_>, targets: &mut Targets, step: &Step) -> Result<(), String> {
  match step {
    Step::Mock { name, mock } => run.mock(name, mock).await,
    Step::Run { binding, target, arg } => {
      let body = targets.body(target)?;
      let arg = match arg {
        Some(expr) => Some(run.value(expr).await?),
        None => None,
      };
      let value = match run.run(&body, target, arg).await? {
        Ok(value) => value,
        Err(fail) => return Err(format!("{} failed: {}: {}", describe(target), fail.kind.as_str(), fail.message)),
      };
      match binding {
        Some(Binding::Name(name)) => run.bind(name, value),
        Some(Binding::Fields(fields)) => {
          let Value::Map(map) = value else { return Err(format!("{} returned {}, not an object to destructure", describe(target), show(&value))) };
          for (field, local) in fields {
            run.bind(local, map.get(field).cloned().unwrap_or(Value::Null));
          }
        }
        None => {}
      }
      Ok(())
    }
    Step::Let { name, value } => {
      let value = run.value(value).await?;
      run.bind(name, value);
      Ok(())
    }
    Step::Fn { name, answer } => {
      let answer = match answer {
        Some(answer) => Some(run.resolve(answer).await?),
        None => None,
      };
      run.fns.lock().insert(name.clone(), MockFn { answer, ..MockFn::default() });
      run.bind(name, Value::str(format!("[mock function {name}]")));
      Ok(())
    }
    Step::Answer { name, answer, once } => {
      let resolved = run.resolve(answer).await?;
      let mut fns = run.fns.lock();
      let mock = fns.get_mut(name).ok_or_else(|| format!("`{name}` is not a mock function"))?;
      match once {
        true => mock.once.push_back(resolved),
        false => mock.answer = Some(resolved),
      }
      Ok(())
    }
    Step::Clear { name, reset } => {
      let mut fns = run.fns.lock();
      let names: Vec<String> = if name.is_empty() { fns.keys().cloned().collect() } else { vec![name.clone()] };
      for name in names {
        let mock = fns.get_mut(&name).ok_or_else(|| format!("`{name}` is not a mock function"))?;
        mock.calls.clear();
        mock.results.clear();
        if *reset {
          mock.answer = None;
          mock.once.clear();
        }
      }
      Ok(())
    }
    Step::Assert(assertion) => check(run, targets, assertion).await,
  }
}

async fn check(run: &mut Run<'_>, targets: &mut Targets, assertion: &Assertion) -> Result<(), String> {
  match assertion {
    Assertion::Ok { value, message } => {
      let value = run.value(value).await?;
      let lead = lead(run, message.as_ref()).await?;
      if !truthy(&value) {
        return Err(format!("{lead}assert.ok: {}", show(&value)));
      }
      Ok(())
    }
    Assertion::Equal { actual, expected, message } => {
      let actual = run.value(actual).await?;
      let expected = run.value(expected).await?;
      let lead = lead(run, message.as_ref()).await?;
      if !same(&actual, &expected) {
        return Err(format!("{lead}assert.equal\n    actual:   {}\n    expected: {}", show(&actual), show(&expected)));
      }
      Ok(())
    }
    Assertion::Rejects { target, arg, kind } => {
      let body = targets.body(target)?;
      let arg = match arg {
        Some(expr) => Some(run.value(expr).await?),
        None => None,
      };
      match run.run(&body, target, arg).await? {
        Ok(value) => Err(format!("assert.rejects: {} returned {}", describe(target), show(&value))),
        Err(fail) => match kind {
          Some(kind) if fail.kind.as_str() != kind => Err(format!("assert.rejects: {} failed with `{}`, not `{kind}`: {}", describe(target), fail.kind.as_str(), fail.message)),
          _ => Ok(()),
        },
      }
    }
    Assertion::Expect { subject, not, matcher, message } => expect(run, targets, subject, *not, matcher, message.as_ref()).await,
  }
}

/// The request line a middleware reads from the `request` a test wrote, built as the host builds it. A field the test left out is what a request with no query, no site and no listed header has.
fn request_line(written: &Value) -> Result<Value, String> {
  let Value::Map(fields) = written else { return Err(format!("request must be an object, got {}", show(written))) };
  for (key, _) in fields.iter() {
    if !RequestField::from_name(key).is_some_and(|field| field.written() != Written::Never) {
      return Err(format!("request.{key} is not a field a test sets; a test sets {}", mock_request_fields()));
    }
  }
  let named = |field: RequestField| match fields.get(field.name()) {
    Some(Value::Str(text)) => Ok(Some(text.to_string())),
    None | Some(Value::Undefined) => Ok(None),
    Some(Value::Null) if field == RequestField::Site => Ok(None),
    Some(other) => Err(format!("request.{} must be a string, got {}", field.name(), show(other))),
  };
  let required = |field: RequestField| named(field)?.ok_or_else(|| format!("request.{} is missing; a test names the method and the path", field.name()));
  let search = named(RequestField::Search)?.unwrap_or_default();
  let headers = match fields.get(RequestField::Headers.name()) {
    Some(Value::Map(headers)) => headers.clone(),
    None | Some(Value::Undefined) => ValueMap::default(),
    Some(other) => return Err(format!("request.headers must be an object, got {}", show(other))),
  };
  Ok(snapfire_fsr_host::middleware_request(&required(RequestField::Method)?, &required(RequestField::Path)?, search.strip_prefix('?').unwrap_or(&search), named(RequestField::Site)?.as_deref(), headers))
}

/// What a failed assertion's report starts with: its message on a line of its own, nothing when it has none. The message is worked out when the assertion runs, as its other arguments are.
async fn lead(run: &mut Run<'_>, message: Option<&Expr>) -> Result<String, String> {
  match message {
    None => Ok(String::new()),
    Some(expr) => {
      let value = run.value(expr).await?;
      Ok(format!("{}\n    ", text(&value).unwrap_or_else(|| show(&value))))
    }
  }
}

async fn expect(run: &mut Run<'_>, targets: &mut Targets, subject: &Subject, not: bool, matcher: &Matcher, message: Option<&Expr>) -> Result<(), String> {
  let how = match subject {
    Subject::Settled { rejects: true, .. } => ".rejects",
    Subject::Settled { .. } => ".resolves",
    _ => "",
  };
  let lead = lead(run, message).await?;
  let header = format!("{lead}expect(received){how}{}.{}({})", if not { ".not" } else { "" }, matcher.name(), if matcher.takes_expected() { "expected" } else { "" });
  let (pass, detail) = match subject {
    Subject::Mock(name) => {
      let (calls, results) = {
        let fns = run.fns.lock();
        let mock = fns.get(name).ok_or_else(|| format!("{header}: `{name}` is not a mock function"))?;
        (mock.calls.clone(), mock.results.clone())
      };
      match matcher {
        Matcher::Calls(matcher) => calls_match(run, matcher, &calls, &results, not).await?,
        Matcher::Value(matcher) => return Err(format!("`{}` reads a value, not a mock function", matcher.name())),
      }
    }
    Subject::Settled { target, arg, rejects } => {
      let body = targets.body(target)?;
      let arg = match arg {
        Some(expr) => Some(run.value(expr).await?),
        None => None,
      };
      let value = match (run.run(&body, target, arg).await?, *rejects) {
        (Ok(value), false) => value,
        (Err(fail), false) => return Err(format!("{header}\n    {} failed instead of returning: {}: {}", describe(target), fail.kind.as_str(), fail.message)),
        (Ok(value), true) => return Err(format!("{header}\n    {} returned instead of failing: {}", describe(target), show(&value))),
        (Err(fail), true) => {
          let mut failure = ValueMap::default();
          failure.insert("kind".to_owned(), Value::str(fail.kind.as_str()));
          failure.insert("message".to_owned(), Value::str(fail.message.clone()));
          Value::Map(failure)
        }
      };
      value_of(run, matcher, &value, not).await?
    }
    Subject::Value(expr) => {
      let value = run.value(expr).await?;
      value_of(run, matcher, &value, not).await?
    }
  };
  if pass == not {
    return Err(format!("{header}\n{detail}"));
  }
  Ok(())
}

/// [`value_match`] for a matcher that reads a value; one that reads a mock function's calls is an error here.
async fn value_of(run: &Run<'_>, matcher: &Matcher, actual: &Value, not: bool) -> Result<(bool, String), String> {
  match matcher {
    Matcher::Value(matcher) => value_match(run, matcher, actual, not).await,
    Matcher::Calls(matcher) => Err(format!("`{}` reads a mock function, not a value", matcher.name())),
  }
}

/// Whether `actual` meets `matcher` and what to say when that is not what was wanted.
async fn value_match(run: &Run<'_>, matcher: &ValueMatcher, actual: &Value, not: bool) -> Result<(bool, String), String> {
  let report = |expected: String| format!("    Expected: {}{expected}\n    Received: {}", if not { "not " } else { "" }, show(actual));
  let compare = |expected: &Value, op: fn(f64, f64) -> bool| matches!((number(actual), number(expected)), (Some(a), Some(b)) if op(a, b));
  Ok(match matcher {
    ValueMatcher::Be(e) | ValueMatcher::Equal(e) => {
      let expected = run.value(e).await?;
      (agree(actual, &expected, false), report(show(&expected)))
    }
    ValueMatcher::StrictEqual(e) => {
      let expected = run.value(e).await?;
      (agree(actual, &expected, true), report(show(&expected)))
    }
    ValueMatcher::Truthy => (truthy(actual), report("a truthy value".to_owned())),
    ValueMatcher::Falsy => (!truthy(actual), report("a falsy value".to_owned())),
    ValueMatcher::Null => (matches!(actual, Value::Null), report("null".to_owned())),
    ValueMatcher::Undefined => (matches!(actual, Value::Undefined), report("undefined".to_owned())),
    ValueMatcher::Defined => (!matches!(actual, Value::Undefined), report("a defined value".to_owned())),
    ValueMatcher::NaN => (number(actual).is_some_and(f64::is_nan), report("NaN".to_owned())),
    ValueMatcher::GreaterThan(e) => {
      let expected = run.value(e).await?;
      (compare(&expected, |a, b| a > b), report(format!("> {}", show(&expected))))
    }
    ValueMatcher::GreaterThanOrEqual(e) => {
      let expected = run.value(e).await?;
      (compare(&expected, |a, b| a >= b), report(format!(">= {}", show(&expected))))
    }
    ValueMatcher::LessThan(e) => {
      let expected = run.value(e).await?;
      (compare(&expected, |a, b| a < b), report(format!("< {}", show(&expected))))
    }
    ValueMatcher::LessThanOrEqual(e) => {
      let expected = run.value(e).await?;
      (compare(&expected, |a, b| a <= b), report(format!("<= {}", show(&expected))))
    }
    ValueMatcher::CloseTo(e, digits) => {
      let expected = run.value(e).await?;
      let digits = match digits {
        Some(d) => number(&run.value(d).await?).unwrap_or(2.0),
        None => 2.0,
      };
      let pass = matches!((number(actual), number(&expected)), (Some(a), Some(b)) if a == b || (a - b).abs() < 10f64.powf(-digits) / 2.0);
      (pass, report(format!("{} to {digits} digits", show(&expected))))
    }
    ValueMatcher::Contain(e) => {
      let expected = run.value(e).await?;
      let pass = match (actual, text(actual), text(&expected)) {
        (Value::Seq(items), _, _) => items.iter().any(|item| agree(item, &expected, false)),
        (_, Some(a), Some(b)) => a.contains(&b),
        _ => false,
      };
      (pass, report(format!("a value containing {}", show(&expected))))
    }
    ValueMatcher::ContainEqual(e) => {
      let expected = run.value(e).await?;
      let pass = matches!(actual, Value::Seq(items) if items.iter().any(|item| agree(item, &expected, false)));
      (pass, report(format!("a list holding an item equal to {}", show(&expected))))
    }
    ValueMatcher::Length(e) => {
      let expected = run.value(e).await?;
      let has = length(actual);
      let pass = matches!((has, number(&expected)), (Some(h), Some(n)) if h as f64 == n);
      (pass, format!("{}\n    Received length: {}", report(format!("length {}", show(&expected))), has.map(|h| h.to_string()).unwrap_or_else(|| "none".to_owned())))
    }
    ValueMatcher::Property(path, value) => {
      let path = run.value(path).await?;
      let keys = keys_of(&path)?;
      let found = walk(actual, &keys);
      let pass = match (found, value) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(at), Some(e)) => agree(at, &run.value(e).await?, false),
      };
      (pass, report(format!("a property at {}", show(&path))))
    }
    ValueMatcher::Match(pattern) => {
      let pass = match text(actual) {
        Some(t) => pattern_matches(run, pattern, &t).await?,
        None => false,
      };
      (pass, report(pattern_label(run, pattern).await?))
    }
    ValueMatcher::MatchObject(e) => {
      let expected = run.value(e).await?;
      (subset(actual, &expected), report(format!("an object matching {}", show(&expected))))
    }
    ValueMatcher::TypeOf(e) => {
      let expected = run.value(e).await?;
      (text(&expected).as_deref() == Some(type_of(actual)), report(format!("a value of type {}", show(&expected))))
    }
    ValueMatcher::OneOf(e) => {
      let expected = run.value(e).await?;
      (matches!(&expected, Value::Seq(items) if items.iter().any(|item| agree(actual, item, false))), report(format!("one of {}", show(&expected))))
    }
    ValueMatcher::Throw(pattern) => {
      let (kind, message) = match actual {
        Value::Map(map) => (map.get("kind").and_then(text).unwrap_or_default(), map.get("message").and_then(text).unwrap_or_default()),
        other => (String::new(), show(other)),
      };
      let pass = match pattern {
        None => true,
        Some(Pattern::Text(e)) => {
          let wanted = text(&run.value(e).await?).unwrap_or_default();
          kind == wanted || message.contains(&wanted)
        }
        Some(Pattern::Regex { source, flags }) => regex_of(source, flags)?.is_match(&format!("{kind} {message}")),
      };
      let wanted = match pattern {
        None => "a failure".to_owned(),
        Some(pattern) => format!("a failure matching {}", pattern_label(run, pattern).await?),
      };
      (pass, format!("    Expected: {}{wanted}\n    Received: {kind}: {message}", if not { "not " } else { "" }))
    }
  })
}

async fn calls_match(run: &Run<'_>, matcher: &CallMatcher, calls: &[Value], results: &[Result<Value, String>], not: bool) -> Result<(bool, String), String> {
  let neg = if not { "not " } else { "" };
  let shown = format!("    Calls: {}", show(&Value::seq(calls.to_vec())));
  let returned: Vec<&Value> = results.iter().filter_map(|r| r.as_ref().ok()).collect();
  let with = |call: &Value, args: &Value| agree(&Value::seq(vec![call.clone()]), args, false);
  let values = |exprs: &[Expr]| {
    let exprs = exprs.to_vec();
    async move {
      let mut out = Vec::new();
      for expr in &exprs {
        out.push(run.value(expr).await?);
      }
      Ok::<_, String>(Value::seq(out))
    }
  };
  Ok(match matcher {
    CallMatcher::Called => (!calls.is_empty(), format!("    Expected: {neg}a call\n{shown}")),
    CallMatcher::CalledOnce => (calls.len() == 1, format!("    Expected: {neg}one call\n{shown}")),
    CallMatcher::CalledTimes(e) => {
      let n = run.value(e).await?;
      (number(&n) == Some(calls.len() as f64), format!("    Expected: {neg}{} calls\n{shown}", show(&n)))
    }
    CallMatcher::CalledWith(args) => {
      let args = values(args).await?;
      (calls.iter().any(|call| with(call, &args)), format!("    Expected: {neg}a call with {}\n{shown}", show(&args)))
    }
    CallMatcher::CalledExactlyOnceWith(args) => {
      let args = values(args).await?;
      (calls.len() == 1 && with(&calls[0], &args), format!("    Expected: {neg}one call, with {}\n{shown}", show(&args)))
    }
    CallMatcher::LastCalledWith(args) => {
      let args = values(args).await?;
      (calls.last().is_some_and(|call| with(call, &args)), format!("    Expected: {neg}a last call with {}\n{shown}", show(&args)))
    }
    CallMatcher::NthCalledWith(n, args) => {
      let n = number(&run.value(n).await?).unwrap_or(0.0) as usize;
      let args = values(args).await?;
      (n >= 1 && calls.get(n - 1).is_some_and(|call| with(call, &args)), format!("    Expected: {neg}call {n} with {}\n{shown}", show(&args)))
    }
    CallMatcher::Returned => (!returned.is_empty(), format!("    Expected: {neg}a return\n    Returns: {}", returned.len())),
    CallMatcher::ReturnedTimes(e) => {
      let n = run.value(e).await?;
      (number(&n) == Some(returned.len() as f64), format!("    Expected: {neg}{} returns\n    Returns: {}", show(&n), returned.len()))
    }
    CallMatcher::ReturnedWith(e) => {
      let expected = run.value(e).await?;
      (returned.iter().any(|value| agree(value, &expected, false)), format!("    Expected: {neg}a return of {}", show(&expected)))
    }
    CallMatcher::LastReturnedWith(e) => {
      let expected = run.value(e).await?;
      (matches!(results.last(), Some(Ok(value)) if agree(value, &expected, false)), format!("    Expected: {neg}a last return of {}", show(&expected)))
    }
  })
}

async fn pattern_matches(run: &Run<'_>, pattern: &Pattern, text_value: &str) -> Result<bool, String> {
  match pattern {
    Pattern::Text(e) => Ok(text(&run.value(e).await?).is_some_and(|wanted| text_value.contains(&wanted))),
    Pattern::Regex { source, flags } => Ok(regex_of(source, flags)?.is_match(text_value)),
  }
}

async fn pattern_label(run: &Run<'_>, pattern: &Pattern) -> Result<String, String> {
  match pattern {
    Pattern::Text(e) => Ok(format!("a string containing {}", show(&run.value(e).await?))),
    Pattern::Regex { source, flags } => Ok(format!("a string matching /{source}/{flags}")),
  }
}

fn regex_of(source: &str, flags: &str) -> Result<regex::Regex, String> {
  regex::RegexBuilder::new(source)
    .case_insensitive(flags.contains('i'))
    .multi_line(flags.contains('m'))
    .dot_matches_new_line(flags.contains('s'))
    .build()
    .map_err(|e| format!("the pattern /{source}/{flags}: {e}"))
}

fn helper_of(value: &Value) -> Option<(String, &ValueMap)> {
  let Value::Map(map) = value else { return None };
  match map.get(EXPECT_MARK) {
    Some(Value::Str(helper)) => Some((helper.to_string(), map)),
    _ => None,
  }
}

/// Whether `actual` meets one of `expect`'s helpers: `any`, `anything`,
/// `objectContaining` and the rest.
fn helper_matches(helper: &str, fields: &ValueMap, actual: &Value) -> bool {
  let Some(helper) = ExpectHelper::from_name(helper) else { return false };
  match helper {
    ExpectHelper::Anything => !matches!(actual, Value::Null | Value::Undefined),
    ExpectHelper::Any => fields.get("of").and_then(text).and_then(|of| AnyOf::from_name(&of)).is_some_and(|of| of.holds(actual)),
    ExpectHelper::ObjectContaining => match (actual, fields.get("value")) {
      (Value::Map(a), Some(Value::Map(e))) => e.iter().filter(|(k, _)| k.as_str() != EXPECT_MARK).all(|(k, v)| a.get(k).is_some_and(|w| agree(w, v, false))),
      _ => false,
    },
    ExpectHelper::ArrayContaining => match (actual, fields.get("value")) {
      (Value::Seq(a), Some(Value::Seq(e))) => e.iter().all(|v| a.iter().any(|w| agree(w, v, false))),
      _ => false,
    },
    ExpectHelper::StringContaining => matches!((text(actual), fields.get("value").and_then(text)), (Some(a), Some(e)) if a.contains(&e)),
    ExpectHelper::StringMatching => {
      let Some(a) = text(actual) else { return false };
      let (source, flags) = match fields.get("source").and_then(text) {
        Some(source) => (source, fields.get("flags").and_then(text).unwrap_or_default()),
        None => (fields.get("value").and_then(text).unwrap_or_default(), String::new()),
      };
      regex_of(&source, &flags).is_ok_and(|re| re.is_match(&a))
    }
    ExpectHelper::CloseTo => match (number(actual), fields.get("value").and_then(number)) {
      (Some(a), Some(b)) => (a - b).abs() < 10f64.powf(-fields.get("digits").and_then(number).unwrap_or(2.0)) / 2.0,
      _ => false,
    },
  }
}

/// `toEqual`'s equality, reading `expect`'s helpers wherever they sit in
/// `expected`. Loose equality lets a bigint equal the whole number it stands
/// for; `strict` does not.
fn agree(actual: &Value, expected: &Value, strict: bool) -> bool {
  if let Some((helper, fields)) = helper_of(expected) {
    let hit = helper_matches(&helper, fields, actual);
    return hit != matches!(fields.get("not"), Some(Value::Bool(true)));
  }
  match (actual, expected) {
    (Value::Seq(x), Value::Seq(y)) => x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| agree(p, q, strict)),
    (Value::Map(x), Value::Map(y)) => {
      let present = |map: &ValueMap| map.iter().filter(|(_, v)| strict || !matches!(v, Value::Undefined)).map(|(k, _)| k.clone()).collect::<Vec<_>>();
      let (here, wanted) = (present(x), present(y));
      here.len() == wanted.len() && wanted.iter().all(|k| x.get(k).zip(y.get(k)).is_some_and(|(w, v)| agree(w, v, strict)))
    }
    (Value::Variant { tag: t, payload: p }, Value::Variant { tag: u, payload: q }) => {
      t == u
        && match (p, q) {
          (Some(p), Some(q)) => agree(p, q, strict),
          (None, None) => true,
          _ => false,
        }
    }
    _ if strict => actual == expected,
    _ => same(actual, expected),
  }
}

/// `toMatchObject`'s subset: every field `expected` names is in `actual` and
/// matches, recursively; a list matches only a list of the same length.
fn subset(actual: &Value, expected: &Value) -> bool {
  if helper_of(expected).is_some() {
    return agree(actual, expected, false);
  }
  match (actual, expected) {
    (Value::Map(a), Value::Map(e)) => e.iter().all(|(k, v)| a.get(k).is_some_and(|w| subset(w, v))),
    (Value::Seq(a), Value::Seq(e)) => a.len() == e.len() && a.iter().zip(e.iter()).all(|(w, v)| subset(w, v)),
    _ => agree(actual, expected, false),
  }
}

fn number(value: &Value) -> Option<f64> {
  match value {
    Value::Int(n) => Some(*n as f64),
    Value::UInt(n) => Some(*n as f64),
    Value::F64(f) => Some(*f),
    Value::F32(f) => Some(*f as f64),
    _ => None,
  }
}

fn text(value: &Value) -> Option<String> {
  match value {
    Value::Str(s) => Some(s.to_string()),
    _ => None,
  }
}

fn length(value: &Value) -> Option<usize> {
  match value {
    Value::Seq(items) => Some(items.len()),
    Value::Str(s) => Some(s.chars().count()),
    Value::Bytes(b) => Some(b.len()),
    _ => None,
  }
}

/// A value's `typeof` as the TypeScript that reads it would say it: an integer is a bigint.
fn type_of(value: &Value) -> &'static str {
  match value {
    Value::Bool(_) => "boolean",
    Value::Int(_) | Value::UInt(_) => "bigint",
    Value::F32(_) | Value::F64(_) => "number",
    Value::Str(_) => "string",
    _ => "object",
  }
}

fn keys_of(path: &Value) -> Result<Vec<String>, String> {
  match path {
    Value::Str(s) => Ok(s.replace('[', ".").replace(']', "").split('.').filter(|k| !k.is_empty()).map(str::to_owned).collect()),
    Value::Seq(items) => items.iter().map(|k| text(k).or_else(|| number(k).map(|n| (n as i64).to_string())).ok_or_else(|| format!("a property path of {}", show(k)))).collect(),
    other => Err(format!("a property path must be a string or a list, got {}", show(other))),
  }
}

fn walk<'v>(value: &'v Value, keys: &[String]) -> Option<&'v Value> {
  let mut at = value;
  for key in keys {
    at = match at {
      Value::Map(map) => map.get(key)?,
      Value::Seq(items) => items.iter().nth(key.parse::<usize>().ok()?)?,
      _ => return None,
    };
  }
  Some(at)
}

fn describe(target: &Target) -> String {
  format!("`{}`", target.export)
}

fn truthy(value: &Value) -> bool {
  match value {
    Value::Null => false,
    Value::Bool(b) => *b,
    Value::Int(n) => *n != 0,
    Value::UInt(n) => *n != 0,
    Value::F32(f) => *f != 0.0,
    Value::F64(f) => *f != 0.0,
    Value::Str(s) => !s.is_empty(),
    _ => true,
  }
}

/// A value as TypeScript would write it, so `1n` and `1` read as different.
/// Equality as a test means it: an integer and a float holding the same whole
/// number are the same value, since a test writes `35` for the `35n` an
/// integer field reads back as and the rest is structural.
fn same(a: &Value, b: &Value) -> bool {
  fn whole(v: &Value) -> Option<f64> {
    match v {
      Value::Int(n) => Some(*n as f64),
      Value::UInt(n) => Some(*n as f64),
      Value::F64(f) if f.fract() == 0.0 => Some(*f),
      Value::F32(f) if f.fract() == 0.0 => Some(*f as f64),
      _ => None,
    }
  }
  match (a, b) {
    (Value::Seq(x), Value::Seq(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
    (Value::Map(x), Value::Map(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
    (Value::Variant { tag: t, payload: p }, Value::Variant { tag: u, payload: q }) => {
      t == u
        && match (p, q) {
          (Some(p), Some(q)) => same(p, q),
          (None, None) => true,
          _ => false,
        }
    }
    _ if a == b => true,
    _ => matches!((whole(a), whole(b)), (Some(x), Some(y)) if x == y && (matches!(a, Value::Int(_) | Value::UInt(_)) != matches!(b, Value::Int(_) | Value::UInt(_)))),
  }
}

pub fn show(value: &Value) -> String {
  let mut out = String::new();
  write_value(value, &mut out);
  out
}

fn write_value(value: &Value, out: &mut String) {
  match value {
    Value::Null => out.push_str("null"),
    Value::Undefined => out.push_str("undefined"),
    Value::Bool(b) => {
      let _ = write!(out, "{b}");
    }
    Value::Int(n) => {
      let _ = write!(out, "{n}n");
    }
    Value::UInt(n) => {
      let _ = write!(out, "{n}n");
    }
    Value::F32(f) => {
      let _ = write!(out, "{f}");
    }
    Value::F64(f) => {
      let _ = write!(out, "{f}");
    }
    Value::Str(s) => {
      let _ = write!(out, "{s:?}");
    }
    Value::Bytes(b) => {
      let _ = write!(out, "<{} bytes>", b.len());
    }
    Value::TypedArray(_) => out.push_str("<typed array>"),
    Value::Seq(items) => {
      out.push('[');
      for (i, item) in items.iter().enumerate() {
        if i > 0 {
          out.push_str(", ");
        }
        write_value(item, out);
      }
      out.push(']');
    }
    Value::Map(map) => {
      if let Some((helper, fields)) = helper_of(value) {
        let _ = write!(out, "expect.{}{helper}(", if matches!(fields.get("not"), Some(Value::Bool(true))) { "not." } else { "" });
        if let Some(of) = fields.get("of").and_then(text) {
          out.push_str(&of);
        } else if let Some(inner) = fields.get("value").or_else(|| fields.get("source")) {
          write_value(inner, out);
        }
        out.push(')');
        return;
      }
      if map.is_empty() {
        out.push_str("{}");
        return;
      }
      out.push_str("{ ");
      for (i, (k, v)) in map.iter().filter(|(k, _)| k.as_str() != CTX_MARK).enumerate() {
        if i > 0 {
          out.push_str(", ");
        }
        let _ = write!(out, "{k:?}: ");
        write_value(v, out);
      }
      out.push_str(" }");
    }
    Value::Variant { tag, payload } => {
      let _ = write!(out, "{tag}");
      if let Some(payload) = payload {
        out.push('(');
        write_value(payload, out);
        out.push(')');
      }
    }
    Value::Ref { kind, id } => {
      let _ = write!(out, "<{kind:?} {id}>");
    }
  }
}
