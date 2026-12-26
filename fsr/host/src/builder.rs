//! `HostBuilder`: what a host is given before `build` and `assemble`, which turns the configuration, the plan, the contracts and the mounts into the tables a host serves from.

use super::*;

/// A `#[service]` block the builder was given: its contract, merged with
/// what the contracts directory holds, plus the transport that answers it.
pub(crate) struct RustService {
  pub(crate) name: String,
  pub(crate) rust_type: String,
  pub(crate) contract: Contract,
  pub(crate) transport: Arc<dyn Transport>,
}

pub struct HostBuilder {
  /// The trace collector, when one was installed. Served under development.
  pub(crate) traces: Option<trace::Traces>,
  /// The paths granted outside the `[files]` roots, shared with the host built and every reload of it.
  pub(crate) file_grants: snapfire_fsr_core::ext::FileGrants,
  pub(crate) artifact: Artifact,
  /// The shell plan's routes, intercepts, themes and sheets. Its other rows
  /// are the app's.
  pub(crate) shell_plan: Manifest,
  pub(crate) shell_theme: Option<snapfire_fsr_ir::PreparedBody>,
  pub(crate) server_modules: ServerModules,
  pub(crate) loader: Option<Loader>,
  pub(crate) app: Option<AppBuilder>,
  pub(crate) services: Option<Arc<Services>>,
  pub(crate) rust_services: Vec<RustService>,
  pub(crate) csrf: Option<Arc<dyn CsrfScheme>>,
  pub(crate) codec: Option<Arc<dyn CookieCodec>>,
  pub(crate) keyring: Option<Arc<Keyring>>,
  pub(crate) transport_override: Option<Arc<dyn Transport>>,
  pub(crate) store: Option<Arc<dyn SessionStore>>,
  pub(crate) shell: Option<Arc<dyn Evaluator>>,
  pub(crate) prerendered: Option<PathBuf>,
  #[cfg(feature = "auth")]
  pub(crate) identity: Option<Arc<dyn IdentityProvider>>,
  #[cfg(feature = "auth")]
  pub(crate) sign_in: crate::signin::RustSignIn,
  pub(crate) reloader: Option<Reloader>,
  pub(crate) sites_mounter: Option<SitesMounter>,
  pub(crate) reload_checks: Vec<Arc<dyn ReloadCheck>>,
  pub(crate) topic_rule: Option<TopicRule>,
  #[cfg(feature = "ws")]
  pub(crate) sockets: Option<Arc<socket::Sockets>>,
  #[cfg(feature = "ws")]
  pub(crate) socket_handler: Option<socket::SocketHandler>,
  #[cfg(feature = "window")]
  pub(crate) attended: Option<crate::window::Attended>,
  pub(crate) mounts: Vec<Mount>,
  /// Overrides `server.http2` for a host built in Rust.
  pub(crate) http2: Option<bool>,
  pub(crate) every_locale: bool,
  pub(crate) public_in_document: bool,
  pub(crate) earlier: Vec<PathBuf>,
  /// Whether the plan holds a lowered body, the only code that formats with locale data.
  pub(crate) lowers: bool,
  /// Everything the builder was given beyond its artifact, in order, so a reload that rebuilds from the artifact installs the same Rust again.
  pub(crate) carried: Vec<Step>,
  pub(crate) pending: Option<HostError>,
}

impl std::fmt::Debug for HostBuilder {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("HostBuilder")
      .field("root", &self.artifact.config.root)
      .finish_non_exhaustive()
  }
}

/// One thing a builder was given beyond its artifact, kept so a rebuild installs the same objects again.
pub(crate) type Step = Arc<dyn Fn(HostBuilder) -> HostBuilder + Send + Sync>;

impl HostBuilder {
  pub(crate) fn app_mut(&mut self, f: impl FnOnce(AppBuilder) -> AppBuilder) -> &mut Self {
    if let Some(app) = self.app.take() {
      self.app = Some(f(app));
    }
    self
  }

  /// Applies `step` and keeps it for a rebuild.
  fn carry(self, step: impl Fn(HostBuilder) -> HostBuilder + Send + Sync + 'static) -> Self {
    let step: Step = Arc::new(step);
    let mut built = step(self);
    built.carried.push(step);
    built
  }

  /// `self` with `steps` applied in order and kept.
  pub(crate) fn replay(mut self, steps: &[Step]) -> Self {
    for step in steps {
      self = step(self);
      self.carried.push(step.clone());
    }
    self
  }

  /// Replaces every client transport with one, keeping the contract the
  /// configuration names. Tests use it; so does a host that reaches its
  /// services some other way.
  pub fn services_over(self, transport: Arc<dyn Transport>) -> Self {
    self.carry(move |mut b| {
      b.transport_override = Some(transport.clone());
      b
    })
  }

  pub fn services(self, services: Arc<Services>) -> Self {
    self.carry(move |mut b| {
      b.services = Some(services.clone());
      b
    })
  }

  /// A service written in Rust, a `#[service]` block, served in process
  /// under its own name through the same registry, interceptors and cache a
  /// client goes through. Its contract joins the contracts directory's; a
  /// `fsr build` that read the block writes the same contract there and one
  /// that disagrees refuses to boot. `services_over` leaves it in place.
  pub fn service<T>(self, service: Arc<T>) -> Self
  where
    T: Transport + DeclaredService + 'static,
  {
    self.carry(move |mut b| {
      b.rust_services.push(RustService {
        name: T::NAME.to_owned(),
        rust_type: std::any::type_name::<T>().to_owned(),
        contract: T::contract(),
        transport: service.clone(),
      });
      b
    })
  }

  /// The CSRF scheme, in place of the one `session.csrf_scheme` names: one
  /// of the three `snapfire_fsr_session` ships or the application's own
  /// `CsrfScheme`.
  pub fn csrf(self, scheme: Arc<dyn CsrfScheme>) -> Self {
    self.carry(move |mut b| {
      b.csrf = Some(scheme.clone());
      b
    })
  }

  /// The cookie codec, in place of `HmacCodec` over the configuration's keys:
  /// the application's own signing or encryption of the session id.
  /// `session.key` and `session.previous_keys` then feed only a `derived`
  /// CSRF scheme.
  pub fn codec(self, codec: Arc<dyn CookieCodec>) -> Self {
    self.carry(move |mut b| {
      b.codec = Some(codec.clone());
      b
    })
  }

  /// The keyring the stock codec and a `derived` scheme sign with, held and
  /// rotated by the application, in place of one built from `session.key`
  /// and `session.previous_keys`; a reload leaves it alone. A builder given
  /// one is kept across a reload.
  pub fn keyring(self, ring: Arc<Keyring>) -> Self {
    self.carry(move |mut b| {
      b.keyring = Some(ring.clone());
      b
    })
  }

  pub fn session_store(self, store: Arc<dyn SessionStore>) -> Self {
    self.carry(move |mut b| {
      b.store = Some(store.clone());
      b
    })
  }

  /// Who may follow which topic on `/_sf/live`, asked once per topic as a
  /// stream opens; a refusal is 403 naming the topic. Without a rule any
  /// topic may be followed by anyone, which is right for a board on a wall
  /// and wrong for a room.
  pub fn topics<F>(mut self, rule: F) -> Self
  where
    F: Fn(&str, &SessionCell, Option<&Identity>) -> bool + Send + Sync + 'static,
  {
    self.topic_rule = Some(Arc::new(rule));
    self
  }

  /// The socket registry to use, for an application that must hold it before
  /// the host exists: a transport of its own pushes into the same one the
  /// host serves from. Without this the host makes its own.
  #[cfg(feature = "ws")]
  pub fn sockets(mut self, sockets: Arc<socket::Sockets>) -> Self {
    self.sockets = Some(sockets);
    self
  }

  /// Serves a desktop window in another process, as `fsr dev --desktop` runs one. Without this the host does so when it was started with `window::ATTENDED` in its environment.
  #[cfg(feature = "window")]
  pub fn attended(mut self, attended: crate::window::Attended) -> Self {
    self.attended = Some(attended);
    self
  }

  /// What the application makes of what a page sends over `/_sf/socket`:
  /// called when a connection joins a topic, once per row it sends and when
  /// it leaves and whatever it answers goes out to that topic as store rows.
  /// Without one the endpoint is a 404. `HostBuilder::topics` still decides
  /// who may open the socket at all.
  #[cfg(feature = "ws")]
  pub fn socket<F>(mut self, handler: F) -> Self
  where
    F: Fn(&socket::Who, socket::On) -> socket::Reply + Send + Sync + 'static,
  {
    self.socket_handler = Some(Arc::new(handler));
    self
  }

  /// Negotiates HTTP/2 as well as HTTP/1.1 on a served connection, which
  /// `server.http2` also sets. The listener carries no TLS, so this is h2c.
  pub fn http2(mut self, on: bool) -> Self {
    self.http2 = Some(on);
    self
  }

  /// Every document carries `[public]` for the browser's config module, whatever the bundle's facts say. For a program whose browser modules the host holds no facts for, as a test runner is.
  pub fn public_in_document(mut self) -> Self {
    self.public_in_document = true;
    self
  }

  /// Formats from every locale's data, which the `intl_compiled` feature builds in. The application's `generated/locale.data` is left unread. For a program that stands in for a browser, as a test runner does.
  pub fn every_locale(mut self) -> Self {
    self.every_locale = true;
    self
  }

  /// Earlier versions of this artifact on disk, each a directory holding its configuration: a file with a hashed name that a static root lacks is served from the same root in theirs, so a page an earlier version rendered still loads its modules. A reload starts from none.
  pub fn earlier(mut self, dirs: impl IntoIterator<Item = PathBuf>) -> Self {
    self.earlier = dirs.into_iter().collect();
    self
  }

  /// The identity provider behind `/auth/login`, `/auth/callback` and
  /// `/auth/logout`, in place of the one `[auth]` names. The login page is
  /// `auth.login` when the section is written, `/login` otherwise.
  #[cfg(feature = "auth")]
  pub fn identity(self, provider: Arc<dyn IdentityProvider>) -> Self {
    self.carry(move |mut b| {
      b.identity = Some(provider.clone());
      b
    })
  }

  /// The provider behind the `[[auth.methods]]` entry named `name` that says `provider = "rust"`:
  /// a check against the application's own accounts, which no config can describe.
  #[cfg(feature = "auth")]
  pub fn identity_method(mut self, name: impl Into<String>, provider: Arc<dyn IdentityProvider>) -> Self {
    self.sign_in.methods.push((name.into(), provider));
    self
  }

  /// Where a `passkey` method written `store = "rust"` keeps its passkeys, in place of a
  /// directory: a store several host copies share.
  #[cfg(feature = "passkey")]
  pub fn passkey_store(mut self, store: Arc<dyn snapfire_fsr_passkey::PasskeyStore>) -> Self {
    self.sign_in.passkeys = Some(store);
    self
  }

  /// Maps what each sign-in or enrol completes with onto the application's own accounts before
  /// the session keeps it, whichever provider is mounted. Without one the session keeps the
  /// provider's subject and an enrol must complete with the subject signed in.
  #[cfg(feature = "auth")]
  pub fn resolver(mut self, resolver: Arc<dyn snapfire_fsr_auth::Resolver>) -> Self {
    self.sign_in.resolver = Some(resolver);
    self
  }

  /// The Rust half of a native pair: `name` is `module.member`, the name its
  /// `native(..)` declaration under `ext/` gives and `reach` what that
  /// declaration says. A plan calling a name nothing registers refuses to build.
  pub fn extension<F>(self, name: impl Into<String>, reach: Reach, f: F) -> Self
  where
    F: Fn(&Ambient, &[Value]) -> Result<Value, Fail> + Send + Sync + 'static,
  {
    let name = name.into();
    let f = Arc::new(f);
    self.carry(move |mut b| {
      let (name, f) = (name.clone(), f.clone());
      b.app_mut(move |app| app.extension(name, reach, move |ambient: &Ambient, args: &[Value]| f(ambient, args)));
      b
    })
  }

  /// The evaluator for the document module, replacing the stock shell.
  /// Where prerendered documents are read from, overriding `server.prerender`.
  pub fn prerendered(self, dir: impl Into<PathBuf>) -> Self {
    let dir = dir.into();
    self.carry(move |mut b| {
      b.prerendered = Some(dir.clone());
      b
    })
  }

  pub fn shell(self, evaluator: Arc<dyn Evaluator>) -> Self {
    self.carry(move |mut b| {
      b.shell = Some(evaluator.clone());
      b
    })
  }

  pub fn route(self, pattern: impl Into<String>, plan: impl IntoPlan) -> Self {
    let (pattern, plan) = (pattern.into(), plan.into_plan());
    self.carry(move |mut b| {
      let (pattern, plan) = (pattern.clone(), plan.clone());
      b.app_mut(move |app| app.route(pattern, plan));
      b
    })
  }

  pub fn not_found(self, plan: impl IntoPlan) -> Self {
    let plan = plan.into_plan();
    self.carry(move |mut b| {
      let plan = plan.clone();
      b.app_mut(move |app| app.not_found(plan));
      b
    })
  }

  pub fn middleware<F, Fut>(self, f: F) -> Self
  where
    F: Fn(RequestCtx, Value) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<Value, ActionError>> + Send + 'static,
  {
    let f = Arc::new(f);
    self.carry(move |mut b| {
      let f = f.clone();
      b.app_mut(move |app| app.middleware(move |ctx: RequestCtx, input: Value| f(ctx, input)));
      b
    })
  }

  pub fn middleware_override<F, Fut>(self, f: F) -> Self
  where
    F: Fn(RequestCtx, Value) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<Value, ActionError>> + Send + 'static,
  {
    let f = Arc::new(f);
    self.carry(move |mut b| {
      let f = f.clone();
      b.app_mut(move |app| app.middleware_override(move |ctx: RequestCtx, input: Value| f(ctx, input)));
      b
    })
  }

  pub fn handler<F, Fut>(self, method: impl Into<String>, pattern: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, Value) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<Value, ActionError>> + Send + 'static,
  {
    let (method, pattern, f) = (method.into(), pattern.into(), Arc::new(f));
    self.carry(move |mut b| {
      let (method, pattern, f) = (method.clone(), pattern.clone(), f.clone());
      b.app_mut(move |app| app.handler(method, pattern, move |ctx: RequestCtx, input: Value| f(ctx, input)));
      b
    })
  }

  pub fn handler_override<F, Fut>(self, method: impl Into<String>, pattern: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, Value) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<Value, ActionError>> + Send + 'static,
  {
    let (method, pattern, f) = (method.into(), pattern.into(), Arc::new(f));
    self.carry(move |mut b| {
      let (method, pattern, f) = (method.clone(), pattern.clone(), f.clone());
      b.app_mut(move |app| app.handler_override(method, pattern, move |ctx: RequestCtx, input: Value| f(ctx, input)));
      b
    })
  }

  pub fn route_override(self, pattern: impl Into<String>, plan: impl IntoPlan) -> Self {
    let (pattern, plan) = (pattern.into(), plan.into_plan());
    self.carry(move |mut b| {
      let (pattern, plan) = (pattern.clone(), plan.clone());
      b.app_mut(move |app| app.route_override(pattern, plan));
      b
    })
  }

  pub fn source<F, Fut>(self, name: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Data, LoadError>> + Send + 'static,
  {
    let (name, f) = (name.into(), Arc::new(f));
    self.carry(move |mut b| {
      let (name, f) = (name.clone(), f.clone());
      b.app_mut(move |app| app.source(name, move |ctx: RequestCtx| f(ctx)));
      b
    })
  }

  pub fn source_override<F, Fut>(self, name: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Data, LoadError>> + Send + 'static,
  {
    let (name, f) = (name.into(), Arc::new(f));
    self.carry(move |mut b| {
      let (name, f) = (name.clone(), f.clone());
      b.app_mut(move |app| app.source_override(name, move |ctx: RequestCtx| f(ctx)));
      b
    })
  }

  /// The trace collector this host serves `/__fsr/traces` from under
  /// development. `trace::install` returns what goes here.
  /// The list of paths granted outside the `[files]` roots that the host reads, for a desktop window made before the host that grants into it. A new builder starts with an empty list of its own.
  pub fn file_grants(mut self, grants: snapfire_fsr_core::ext::FileGrants) -> Self {
    self.file_grants = grants;
    self
  }

  pub fn traces(mut self, traces: Option<trace::Traces>) -> Self {
    self.traces = traces;
    self
  }

  /// Registers the application's own Rust under the name a body reaches it
  /// with, `ctx.native.<name>.<method>()`.
  pub fn native(self, name: impl Into<String>, module: Arc<dyn snapfire_fsr_runtime::Native>) -> Self {
    let name = name.into();
    self.carry(move |mut b| {
      let (name, module) = (name.clone(), module.clone());
      b.app_mut(move |app| app.native(name, module));
      b
    })
  }

  /// Registers a `#[native]` module under the name the build declares for it: the struct's own in snake case, or the one `#[native(name = "...")]` gives.
  pub fn native_module(self, module: Arc<dyn snapfire_fsr_runtime::Native>) -> Self {
    self.carry(move |mut b| {
      let module = module.clone();
      b.app_mut(move |app| app.native_module(module));
      b
    })
  }

  /// Lowered bodies compiled into the application, the `BODIES` of a `generated/bodies.rs`, for the shell or a mounted site.
  pub fn bodies(self, bodies: &'static [crate::bodies::Native]) -> Self {
    self.carry(move |mut b| {
      b.app_mut(move |app| app.bodies(bodies));
      b
    })
  }

  pub fn source_impl(self, name: impl Into<String>, source: Arc<dyn DataSource>) -> Self {
    let name = name.into();
    self.carry(move |mut b| {
      let (name, source) = (name.clone(), source.clone());
      b.app_mut(move |app| app.source_impl(name, source));
      b
    })
  }

  /// Describes the segment whose data source is `name`, title and
  /// description, once its data has loaded; the innermost described segment
  /// on a plan wins.
  pub fn meta(self, name: impl Into<String>, meta: Arc<dyn Metadata>) -> Self {
    let name = name.into();
    self.carry(move |mut b| {
      let (name, meta) = (name.clone(), meta.clone());
      b.app_mut(move |app| app.meta(name, meta));
      b
    })
  }

  pub fn action<F, Fut>(self, id: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, Value) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Value, ActionError>> + Send + 'static,
  {
    let (id, f) = (id.into(), Arc::new(f));
    self.carry(move |mut b| {
      let (id, f) = (id.clone(), f.clone());
      b.app_mut(move |app| app.action(id, move |ctx: RequestCtx, input: Value| f(ctx, input)));
      b
    })
  }

  /// One handler of an island a template renders. `module` is what the
  /// placement names and `name` is what its markup binds with
  /// `data-sf-on="click:<name>"`; the handler answers with the state the
  /// module is rendered from next.
  pub fn island_handler<F, Fut>(self, module: impl Into<String>, name: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, IslandEvent) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Value, ActionError>> + Send + 'static,
  {
    let (module, name, f) = (module.into(), name.into(), Arc::new(f));
    self.carry(move |mut b| {
      let (module, name, f) = (module.clone(), name.clone(), f.clone());
      b.app_mut(move |app| app.island_handler(module, name, move |ctx: RequestCtx, event: IslandEvent| f(ctx, event)));
      b
    })
  }

  pub fn action_override<F, Fut>(self, id: impl Into<String>, f: F) -> Self
  where
    F: Fn(RequestCtx, Value) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Value, ActionError>> + Send + 'static,
  {
    let (id, f) = (id.into(), Arc::new(f));
    self.carry(move |mut b| {
      let (id, f) = (id.clone(), f.clone());
      b.app_mut(move |app| app.action_override(id, move |ctx: RequestCtx, input: Value| f(ctx, input)));
      b
    })
  }

  pub fn evaluator<P>(self, predicate: P, evaluator: Arc<dyn Evaluator>) -> Self
  where
    P: Fn(&ModuleId) -> bool + Send + Sync + 'static,
  {
    let predicate = Arc::new(predicate);
    self.carry(move |mut b| {
      let (predicate, evaluator) = (predicate.clone(), evaluator.clone());
      b.app_mut(move |app| app.evaluator(move |module: &ModuleId| predicate(module), evaluator));
      b
    })
  }

  /// Mounts a site under the prefix its own `[site]` names: its routes join
  /// the shell's under the shell's root layout, its ids stay prefixed, its
  /// clients register under `<name>:`, its middleware runs after the shell's.
  pub fn mount(mut self, mount: Mount) -> Self {
    self.mounts.push(mount);
    self
  }

  /// The configuration this builder was made from.
  pub fn config(&self) -> &Config {
    &self.artifact.config
  }

  /// How the artifact was read, `None` for a builder made from one in memory.
  /// A sites mounter reads each site through `Loader::mount` on it, so a
  /// site's secrets decrypt the way the shell's do.
  pub fn loader(&self) -> Option<&Loader> {
    self.loader.as_ref()
  }

  /// How `Host::reload` rebuilds the tables: a builder for the application as
  /// it stands on disk, with whatever this builder was given added again.
  /// How the sites are mounted again on [`Host::reload_sites`]. The step is
  /// handed a builder the host made from the shell's boot inputs and returns it
  /// with the sites of the moment mounted; it never makes a builder of its own,
  /// so it cannot reread the shell's configuration or plan.
  /// A check run over every candidate a reload produces, after the host's own
  /// probes and before the swap; `Err` refuses the candidate with the reason.
  /// Kept by the host across reloads; a builder a reloader returns carries none.
  pub fn reload_check(mut self, check: Arc<dyn ReloadCheck>) -> Self {
    self.reload_checks.push(check);
    self
  }

  pub fn sites_mounter<F>(mut self, f: F) -> Self
  where
    F: Fn(HostBuilder) -> Result<HostBuilder, HostError> + Send + Sync + 'static,
  {
    self.sites_mounter = Some(Box::new(f));
    self
  }

  pub fn reloader<F>(mut self, f: F) -> Self
  where
    F: Fn() -> Result<HostBuilder, HostError> + Send + Sync + 'static,
  {
    self.reloader = Some(Box::new(f));
    self
  }

  pub fn build(mut self) -> Result<Host, HostError> {
    crate::lifeline::hold(self.file_grants.clone());
    let reload_checks = std::mem::take(&mut self.reload_checks);
    let traces = self.traces.take();
    let file_grants = self.file_grants.clone();
    let reloader = self.reloader.take();
    let chosen_csrf = self.csrf.take();
    let chosen_codec = self.codec.take();
    let chosen_ring = self.keyring.take();
    let sites_mounter = self.sites_mounter.take();
    let carried = std::mem::take(&mut self.carried);
    let shell_inputs = sites_mounter.is_some().then(|| Arc::new(self.artifact.clone()));
    let loader = self.loader.take();
    let mounted = !self.mounts.is_empty();
    let store = self.store.take();
    let topic_rule = self.topic_rule.take();
    #[cfg(feature = "ws")]
    let socket_handler = self.socket_handler.take();
    #[cfg(feature = "ws")]
    let sockets = self.sockets.take().unwrap_or_else(|| Arc::new(socket::Sockets::new()));
    #[cfg(feature = "window")]
    let attended = self.attended.take().or_else(crate::window::Attended::from_environment);
    let http2 = self.http2;
    let handed_services = self.services.is_some();
    let needs = crate::features::needs(&self.artifact.config, false, false)?;
    // A template is checked once the evaluators are known, by `templates_answered`.
    let missing: Vec<&crate::features::Need> = needs
      .iter()
      .filter(|need| !need.met_by(crate::features::built))
      .filter(|need| match need.instead {
        Some(crate::features::Instead::Services) => !handed_services,
        Some(crate::features::Instead::Evaluator) => false,
        None => true,
      })
      .collect();
    if !missing.is_empty() {
      return Err(HostError::Config(self.artifact.config.root.clone(), crate::features::refusal(&missing)));
    }
    let (tables, mut config) = self.assemble()?;
    if config.session.key.is_none() && config.dev() {
      config.session.key = Some(config::Secret::new(snapfire_fsr_session::random_token()));
    }
    if config.runtime_values().iter().any(|value| value.state == config::ValueState::Placeholder) {
      return Err(placeholder_session_key(&config));
    }
    if let Some(value) = config.runtime_values().into_iter().find(|value| value.key.starts_with("secrets.") && value.state == config::ValueState::Missing) {
      return Err(HostError::Config(config.config_dir(), format!("`{}` has no value and a client sends it; set {} or write it encrypted in a configuration file the host reads", value.key, value.env)));
    }
    let ttl = config.session_ttl()?;
    let store: Option<Arc<dyn SessionStore>> = match store {
      Some(store) => Some(store),
      None => match config.session.store.as_str() {
        "cookie" => None,
        "memory" => Some(Arc::new(MemorySessionStore::new(config.session.capacity))),
        "service" => {
          let client = format!(
            "{}{}",
            config.site.as_ref().map(SiteSection::prefix).unwrap_or_default(),
            config.session.client.clone().unwrap_or_default()
          );
          Some(Arc::new(ServiceSessionStore::new(tables.app.services.clone(), client, ttl)))
        }
        other => return Err(HostError::Value("session.store".to_owned(), other.to_owned())),
      },
    };
    let (ring, owned_ring) = match chosen_ring {
      Some(ring) => (ring, None),
      None => {
        if config.session.key.is_none() {
          return Err(missing_session_key(&config));
        }
        let ring = Arc::new(Keyring::from_keys(session_keys(&config)));
        (ring.clone(), Some(ring))
      }
    };
    let scheme: Arc<dyn CsrfScheme> = match chosen_csrf {
      Some(scheme) => scheme,
      None => match config.session.csrf_scheme.as_str() {
        "derived" => Arc::new(snapfire_fsr_session::Derived::over(ring.clone())),
        "session" => Arc::new(snapfire_fsr_session::PerSession::new()),
        _ => Arc::new(snapfire_fsr_session::SingleUse::new(config.session.csrf_outstanding as usize)),
      },
    };
    let session_config = SessionConfig::default().ttl(ttl).secure(config.session.secure).max_bytes(usize::try_from(config.session.max_bytes).unwrap_or(usize::MAX));
    let sessions = match store {
      Some(store) => {
        let codec: Arc<dyn CookieCodec> = match chosen_codec {
          Some(codec) => codec,
          None => Arc::new(HmacCodec::over(ring.clone())),
        };
        Sessions::with_codec(store, config.session.key.as_ref().map(config::Secret::expose).unwrap_or_default().as_bytes(), codec, session_config)
      }
      None if chosen_codec.is_some() => {
        return Err(HostError::Config(config.config_dir(), "session.store = \"cookie\" seals the record into the cookie, so a cookie codec has no id to sign; drop the codec or keep sessions in a store".to_owned()));
      }
      None => Sessions::sealed(Arc::new(snapfire_fsr_session::SealedCookie::over(ring.clone())), session_config),
    }
    .with_csrf(scheme);
    let changed = config.dev().then(|| Reload::new(16));
    let http2 = http2.unwrap_or(config.server.http2);
    #[cfg(not(feature = "tls"))]
    if config.server.tls.is_some() {
      return Err(HostError::Config(
        config.root.clone(),
        "[server.tls] needs the host's `tls` feature, which is off by default".to_owned(),
      ));
    }
    #[cfg(feature = "tls")]
    let (tls, tls_reload) = match &config.server.tls {
      Some(section) => {
        let reload = match section.reload.as_str() {
          "none" => None,
          name @ ("hup" | "usr1" | "usr2") => Some(name.to_owned()),
          other => {
            let why = format!("server.tls.reload `{other}` is not a signal; hup, usr1, usr2 or none");
            return Err(HostError::Config(config.root.clone(), why));
          }
        };
        let (cert, key) = section.files(&config.root);
        let alpn = section.alpn.clone().unwrap_or_else(|| default_alpn(http2));
        (Some(Arc::new(tls::Tls::load(cert, key, alpn)?)), reload)
      }
      None => (None, None),
    };
    Ok(Host {
      #[cfg(feature = "window")]
      attending: attended.map(crate::window::Attending::new),
      traces,
      live: parking_lot::RwLock::new(Arc::new(tables)),
      sessions,
      changed,
      topics: Topics::new(64),
      topic_rule,
      #[cfg(feature = "ws")]
      sockets,
      #[cfg(feature = "ws")]
      socket_handler,
      reloader,
      loader,
      shell_inputs,
      carried,
      mounted,
      sites_mounter,
      #[cfg(feature = "sites_reload")]
      sites_reload: tokio::sync::Mutex::new(()),
      reload_checks,
      csrf: crate::CsrfTokens::of(&config.session.csrf),
      trusted_origins: config.trusted_origins(),
      session_shape: session_shape(&config),
      keyring: owned_ring,
      trace_ring: ring,
      max_body: config.server.max_body,
      max_upload: config.server.max_upload,
      hosts: config.server.hosts.iter().map(|h| h.to_lowercase()).collect(),
      secure_cookies: config.session.secure,
      origin: config.origin()?,
      http2,
      shutdown_grace: std::time::Duration::from_secs(config.server.shutdown_grace),
      draining: tokio::sync::watch::Sender::new(false),
      afters: Default::default(),
      file_grants,
      #[cfg(feature = "tls")]
      tls,
      #[cfg(feature = "tls")]
      tls_reload,
      report_listen: config.server.listen,
    })
  }

  /// Everything but the sessions: the tables a request reads, checked the
  /// way a boot checks them and the configuration they came from.
  pub(crate) fn assemble(mut self) -> Result<(Tables, Config), HostError> {
    if let Some(e) = self.pending.take() {
      return Err(e);
    }
    let Artifact { config, plan, contract: mut own_contract, collections: _ } = self.artifact;
    match self.every_locale {
      true => snapfire_fsr_ir::intl_data::IntlData::uninstall(),
      false => locale::install_data(&config, &plan, self.lowers).map_err(|e| HostError::Config(config.root.clone(), e))?,
    }
    let manifest = self.shell_plan;

    config.session_ttl()?;
    if !matches!(config.session.store.as_str(), "memory" | "service" | "cookie") {
      return Err(HostError::Value(
        "session.store".to_owned(),
        config.session.store.clone(),
      ));
    }
    leaks(&config, &self.server_modules)?;

    let mut service_rows = Vec::new();
    let mut bearer_rows: Vec<(String, String)> = Vec::new();
    let mut contract = own_contract.clone().unwrap_or_default();
    let mut transports: Vec<(String, Arc<dyn Transport>)> = Vec::new();
    let build_clients = self.services.is_none();
    if build_clients {
      clients_of(
        &config,
        self.transport_override.is_none(),
        &mut contract,
        &mut transports,
        &mut service_rows,
        &mut bearer_rows,
      )?;
    }
    let mut rust_transports: Vec<(String, Arc<dyn Transport>)> = Vec::new();
    for rust in std::mem::take(&mut self.rust_services) {
      contract.adopt(rust.contract, &rust.rust_type).map_err(|e| {
        HostError::Service(rust.name.clone(), format!("{e}; the contracts directory and the Rust disagree, so run fsr build"))
      })?;
      service_rows.push((rust.name.clone(), "rust".to_owned(), rust.rust_type));
      rust_transports.push((rust.name, rust.transport));
    }
    {
      use snapfire_fsr_service::fetch::{fetch_contract, FETCH_SERVICE};
      contract.merge(fetch_contract(), FETCH_SERVICE).map_err(|e| HostError::Service(FETCH_SERVICE.to_owned(), format!("{e}; `fetch` in a body calls the built-in service of that name")))?;
      #[cfg(feature = "http")]
      transports.push((FETCH_SERVICE.to_owned(), Arc::new(snapfire_fsr_service::fetch::FetchTransport::new(snapfire_fsr_service::fetch::FetchOrigins::listed(config.fetch.origins.clone())))));
    }

    let (mut sheets, attributed) = route_sheets(&manifest.sheets, config.bundle.as_ref(), served_bundle(&config));
    let shell_module = config.document.shell.clone();
    let shell_theme = self.shell_theme.take();
    let mut themes: HashMap<String, (String, bool)> = manifest.themes.iter().map(|row| (row.module.clone(), (row.name.clone(), row.force))).collect();
    let mut app = self.app.take().expect("the builder holds its app until build");
    let mut taken: Vec<String> = manifest.routes.iter().map(|r| r.pattern.clone()).collect();
    let mut sites = Vec::new();
    let mut site_bodies: HashMap<String, (Option<snapfire_fsr_ir::PreparedBody>, Option<snapfire_fsr_ir::PreparedBody>)> = HashMap::new();
    let mut probes: Vec<(String, Probe)> = Vec::new();
    let mut site_reports = Vec::new();
    let mut published: std::collections::BTreeMap<String, Value> = std::collections::BTreeMap::new();
    let mut installable: Vec<Value> = Vec::new();
    let mut statics: Vec<StaticRootResolved> = config
      .statics
      .iter()
      .map(|root| StaticRootResolved {
        route: root.route.trim_end_matches('/').to_owned(),
        dir: config.resolve(&root.dir),
        fallback: root.fallback.clone(),
        earlier: Vec::new(),
      })
      .collect();
    add_earlier(&mut statics, &self.earlier, |_| true);
    if let Some(dir) = &config.shell_vendor {
      if !statics.iter().any(|s| s.route == "/static/js/vendor") {
        statics.push(StaticRootResolved {
          route: "/static/js/vendor".to_owned(),
          dir: dir.clone(),
          fallback: None,
          earlier: Vec::new(),
        });
      }
    }
    let serve_client = config.serves_client();
    let client_minified = config.document.client.minified(config.dev());
    let mut import_map = match &config.document.import_map {
      Some(rel) => {
        let path = config.resolve(rel);
        let text = std::fs::read_to_string(&path).map_err(|e| HostError::Io(path, e))?;
        let text = match (serve_client, bundle_externals(&config, &self.mounts)) {
          (false, _) => text,
          (true, Some(imported)) => client::with_imported_entries(&text, &imported),
          (true, None) => client::with_import_entries(&text),
        };
        Some(bundle_urls(&served_client_urls(&text, serve_client, client_minified, config.dev()), served_bundle(&config)))
      }
      None => None,
    };
    let preload = match config.document.module_preload {
      true => preload_set(&config, import_map.as_deref(), served_bundle(&config)),
      false => Vec::new(),
    };
    let mut hashed_names: Vec<(String, HashMap<String, String>)> = served_bundle(&config).map(hashed_names_of).into_iter().collect();
    let mut mounted: Vec<(String, PathBuf)> = Vec::with_capacity(self.mounts.len());
    let site_apps: Vec<(String, PathBuf)> = self.mounts.iter().map(|mount| (mount.name.clone(), mount.artifact.config.app.clone())).collect();
    for mut mount in std::mem::take(&mut self.mounts) {
      let site = mount.artifact.config.site.clone().ok_or_else(|| {
        HostError::Mount(
          mount.name.clone(),
          "the artifact's configuration has no [site] section".to_owned(),
        )
      })?;
      if site.name != mount.name {
        return Err(HostError::Mount(
          mount.name.clone(),
          format!("the artifact is the site `{}`", site.name),
        ));
      }
      let contract_checked = crate::contract::fits(&config.app, &mount.artifact.config.app).map_err(|why| HostError::Mount(mount.name.clone(), why))?;
      let site_pwa = match &mount.artifact.config.pwa {
        Some(section) => {
          let made = crate::pwa::site(&mount.artifact.config, section, &site.at, &config, config.pwa.as_ref())?;
          installable.push(Value::Map(
            [("name", Value::str(&made.name)), ("at", Value::str(&site.at)), ("root", Value::str(site.under("/"))), ("manifest", Value::str(&made.route)), ("id", Value::str(&made.id))]
              .into_iter()
              .map(|(k, v)| (k.to_owned(), v))
              .collect(),
          ));
          Some(made)
        }
        None => None,
      };
      if sites.iter().any(|s: &SiteTables| s.at == site.at)
        || taken
          .iter()
          .any(|r| *r == site.at || r.starts_with(&format!("{}/", site.at)))
      {
        return Err(HostError::Mount(
          mount.name.clone(),
          format!("`{}` is already served", site.at),
        ));
      }
      let mut site_manifest =
        Manifest::from_text(&mount.artifact.plan).map_err(|e| HostError::Mount(mount.name.clone(), e.to_string()))?;
      missing_env(&site_manifest)?;
      mounted.push((std::mem::take(&mut mount.artifact.plan), mount.artifact.config.app.clone()));
      let engine_rows: Vec<String> = site_manifest
        .sources
        .iter()
        .filter(|r| r.owner == RowOwner::Engine)
        .map(|r| r.id.clone())
        .chain(
          site_manifest
            .actions
            .iter()
            .filter(|r| r.owner == RowOwner::Engine)
            .map(|r| r.id.clone()),
        )
        .chain(
          site_manifest
            .handlers
            .iter()
            .filter(|r| r.owner == RowOwner::Engine)
            .map(|r| r.id.clone()),
        )
        .collect();
      if !engine_rows.is_empty() && !mount.allow_engine {
        return Err(HostError::Mount(
          mount.name.clone(),
          format!(
            "engine-owned rows {}; set allow_engine = true to mount them",
            engine_rows.join(", ")
          ),
        ));
      }
      leaks(&mount.artifact.config, &ServerModules::of(&site_manifest)).map_err(|e| HostError::Mount(mount.name.clone(), e.to_string()))?;
      let mut publishes = Vec::new();
      if let Some(text) = &mount.artifact.collections {
        let named = crate::mount::collections_of(text).map_err(|e| HostError::Mount(mount.name.clone(), format!("{}: {e}", crate::config::COLLECTIONS_FILE)))?;
        for (collection, entries) in named {
          publishes.push((collection.clone(), match &entries { Value::Seq(items) => items.len(), _ => 0 }));
          published.insert(crate::mount::collection_key(&mount.name, &collection), entries);
        }
      }
      let site_consts = (!site_manifest.consts.is_empty()).then_some(&site_manifest.consts);
      let prepared = |body: Option<snapfire_fsr_ir::Body>| body.map(|body| snapfire_fsr_ir::PreparedBody::new(body, site_consts));
      let bodies = (prepared(site_manifest.middleware.take()), prepared(site_manifest.theme.take()));
      site_bodies.insert(mount.name.clone(), bodies);
      themes.extend(site_manifest.themes.iter().map(|row| (row.module.clone(), (row.name.clone(), row.force))));
      graft(&manifest, &mut site_manifest, &shell_module);
      site_manifest.not_found = None;
      taken.extend(site_manifest.routes.iter().map(|r| r.pattern.clone()));
      let site_sheet_rows = std::mem::take(&mut site_manifest.sheets);
      app.mount_plan(site_manifest).map_err(|e| HostError::Mount(mount.name.clone(), e.to_string()))?;
      if let Some(site_contract) = &mount.artifact.contract {
        contract
          .merge(site_contract.clone(), &format!("site {}", mount.name))
          .map_err(|e| HostError::Mount(mount.name.clone(), e.to_string()))?;
      }
      if build_clients {
        clients_of(
          &mount.artifact.config,
          self.transport_override.is_none(),
          &mut contract,
          &mut transports,
          &mut service_rows,
          &mut bearer_rows,
        )
        .map_err(|e| HostError::Mount(mount.name.clone(), e.to_string()))?;
      }
      let mut ignored = Vec::new();
      let mut added: Vec<StaticRootResolved> = Vec::new();
      for root in &mount.artifact.config.statics {
        let route = root.route.trim_end_matches('/').to_owned();
        if route.starts_with(&site.at) && !statics.iter().chain(&added).any(|s| s.route == route) {
          added.push(StaticRootResolved {
            route,
            dir: mount.artifact.config.resolve(&root.dir),
            fallback: root.fallback.clone(),
            earlier: Vec::new(),
          });
        } else {
          ignored.push(format!("static {route}"));
        }
      }
      add_earlier(&mut added, &mount.earlier, |route| route.starts_with(&site.at));
      statics.extend(added);
      for section in ["session", "auth", "locales", "cache"] {
        let set = match section {
          "session" => true,
          "auth" => mount.artifact.config.auth.is_some(),
          "locales" => mount.artifact.config.locales.is_some(),
          _ => mount.artifact.config.cache.is_some(),
        };
        if set {
          ignored.push(section.to_owned());
        }
      }
      if let Some(rel) = &mount.artifact.config.document.import_map {
        let path = mount.artifact.config.resolve(rel);
        let theirs = std::fs::read_to_string(&path).map_err(|e| HostError::Io(path, e))?;
        let merged = merge_import_maps(import_map.as_deref(), &theirs);
        let merged = bundle_urls(&merged, served_under(mount.artifact.config.bundle.as_ref(), config.dev()));
        import_map = Some(served_client_urls(&merged, serve_client, client_minified, config.dev()));
      }
      site_reports.push(SiteReport {
        name: mount.name.clone(),
        at: site.at.clone(),
        artifact: mount.artifact.config.root.clone(),
        version: mount.version.clone(),
        hash: mount.hash.clone(),
        ignored,
        publishes,
        contract_unchecked: !contract_checked,
      });
      let site_bundle = served_under(mount.artifact.config.bundle.as_ref(), config.dev());
      let (site_sheets, site_attributed) = route_sheets(&site_sheet_rows, mount.artifact.config.bundle.as_ref(), site_bundle);
      sheets.extend(site_sheets);
      hashed_names.extend(site_bundle.map(hashed_names_of));
      probes.extend(site.probe.iter().cloned().map(|probe| (mount.name.clone(), probe)));
      sites.push(SiteTables {
        name: mount.name.clone(),
        at: site.at.clone(),
        middleware: None,
        theme: None,
        styles: served_urls(unattributed(mount.artifact.config.document.styles.clone().unwrap_or_default(), mount.artifact.config.bundle.as_ref(), &site_attributed), site_bundle),
        entry: mount.artifact.config.document.entry.as_deref().map(|entry| served_url(entry, site_bundle)),
        preload: match config.document.module_preload {
          true => {
            let mut theirs = preload_set(&mount.artifact.config, import_map.as_deref(), site_bundle);
            theirs.retain(|url| !preload.contains(url));
            theirs
          }
          false => Vec::new(),
        },
        pwa: site_pwa,
      });
    }
    sites.sort_by(|a, b| b.at.len().cmp(&a.at.len()).then(a.at.cmp(&b.at)));
    let app_contract = if site_reports.is_empty() {
      own_contract.take()
    } else {
      Some(contract.clone())
    };

    #[cfg(feature = "auth")]
    let refresh = Arc::new(crate::service_provider::ProviderRefresh::default());
    let services = match self.services {
      Some(services) => services,
      None => {
        let mut builder = Services::builder()
          .contract(contract)
          .intercept(Arc::new(TraceInterceptor::new()))
          .intercept(Arc::new(IdentityInterceptor::new()));
        if let Some(cache) = &config.cache {
          if let Some(data) = cache.data_cache() {
            builder = builder.data_cache(data.capacity.unwrap_or(cache.capacity));
          }
        }
        let mut by_key: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for (client, key) in &bearer_rows {
          by_key.entry(key.clone()).or_default().push(client.clone());
        }
        for (key, clients) in by_key {
          let interceptor = CredentialInterceptor::bearer(key).only(clients);
          #[cfg(feature = "auth")]
          let interceptor = interceptor.refreshing(refresh.clone());
          builder = builder.intercept(Arc::new(interceptor));
        }
        match &self.transport_override {
          Some(transport) => builder = builder.default_transport(transport.clone()),
          None => {
            for (name, transport) in transports {
              builder = builder.transport(name, transport);
            }
          }
        }
        for (name, transport) in rust_transports {
          builder = builder.transport(name, transport);
        }
        builder
          .try_build()
          .map_err(|e| HostError::Value("cache.data".to_owned(), e.to_string()))?
      }
    };

    let shell_path = config.document.shell.split('#').next().unwrap_or("shell").to_owned();
    let locales = match &config.locales {
      Some(section) => Locales::from_section(section).map_err(|e| {
        HostError::Config(
          config.sources.first().cloned().unwrap_or_else(|| config.root.clone()),
          e,
        )
      })?,
      None => Locales::single(),
    };
    let shell: Arc<dyn Evaluator> = self.shell.take().unwrap_or_else(|| Arc::new(shell::DocumentShell { slot_order: config.store.slot_order.clone(), locales: locales.supported.clone() }));
    app = app.slot_order(config.store.slot_order.clone()).locales(locales.supported.clone());
    if let Some(contract) = app_contract {
      app = app.contract(contract);
    }
    let (live, live_loads, cache_row): (Arc<dyn NodeCache>, Arc<dyn LoadCache>, Option<(u64, String)>) = match (config.cache_ttl()?, &config.cache) {
      (Some(ttl), Some(section)) => (
        Arc::new(FibreCache::bounded(section.capacity, ttl)),
        Arc::new(FibreLoadCache::bounded(section.capacity, ttl)),
        Some((section.capacity, section.ttl.clone())),
      ),
      _ => (Arc::new(NoCache), Arc::new(NoLoadCache), None),
    };
    let (catalogs, page_messages) = locale::load_messages(&config.app, &locales.default).map_err(|e| HostError::Config(config.root.clone(), e))?;
    let catalogs = Arc::new(catalogs);
    if !catalogs.is_empty() {
      app = app.catalogs(catalogs.clone());
    }
    app = app.config(public_values(&config));
    if !site_reports.is_empty() {
      app = app.extension("content.collection", Reach::Body, snapfire_fsr_ir::std::content::collections(Ok(published)));
      app = app.extension("content.installable", Reach::Body, snapfire_fsr_ir::std::content::installable(Value::seq(installable)));
    }
    app = app.files(Arc::new(snapfire_fsr_core::ext::FileRoots::new(config.app.clone(), config.files.roots.iter().map(std::path::PathBuf::from).collect()).with_grants(self.file_grants.clone())));
    let catalog_rows = catalogs.rows();
    app = app.bearer_services(bearer_rows.iter().map(|(client, _)| client.clone()));
    let prerendered = self
      .prerendered
      .take()
      .or_else(|| config.server.prerender.as_deref().map(|rel| config.resolve(rel)));
    let mut plans: Vec<&str> = vec![plan.as_str()];
    plans.extend(mounted.iter().map(|(plan, _)| plan.as_str()));
    let mut apps: Vec<&Path> = vec![config.app.as_path()];
    apps.extend(mounted.iter().map(|(_, app)| app.as_path()));
    let build = build_of(&plans, &apps)?;
    let prerender_stale = prerendered.as_deref().is_some_and(|dir| written_by_another(dir, &build));
    // Development renders live, so its loads and renders come from the sources rather than the directory's memo.
    let memo_from_dir = !prerender_stale && !config.dev();
    let warm = Arc::new(WarmLoads::with_live(
      prerendered
        .as_ref()
        .filter(|_| memo_from_dir)
        .map(|dir| warm_from_file(&dir.join(LOADS_FILE)))
        .unwrap_or_default(),
      live_loads,
    ));
    let warmed_count = warm.len();
    app = app.loads(warm.clone());
    if let (Some(ttl), Some(section)) = (config.cache_ttl()?, &config.cache) {
      app = app.function_memo(Arc::new(snapfire_fsr_runtime::FibreCallMemo::bounded(section.capacity, ttl))).refresher(snapfire_fsr_runtime::Refresher::new(Arc::new(TokioSpawn)));
    }
    let renders = Arc::new(WarmRenders::new(
      prerendered
        .as_ref()
        .filter(|_| memo_from_dir)
        .map(|dir| renders_from_file(&dir.join(RENDERS_FILE)))
        .unwrap_or_default(),
      live,
    ));
    let rendered_count = renders.len();
    app = app.cache(renders.clone());
    let extension_rows: Vec<String> = app
      .extensions()
      .names()
      .into_iter()
      .filter(|name| {
        !snapfire_fsr_ir::STANDARD
          .iter()
          .any(|member| format!("{}.{}", member.module, member.name) == *name)
      })
      .collect();
    let app = app.services(services);
    #[cfg(not(feature = "tera"))]
    let stock_templates: Option<Vec<String>> = None;
    let assets_manifest = crate::assets::AssetsManifest::read(&config.app);
    #[cfg(feature = "tera")]
    let (app, stock_templates) = match tera::evaluator(&config.app, assets_manifest.as_ref())? {
      Some((evaluator, names)) if !app.covers(&ModuleId::new("probe.tera", "default")) => (app.evaluator(is_template_module, Arc::new(evaluator)), Some(names)),
      _ => (app, None),
    };
    let app = app.evaluator(move |m: &ModuleId| m.path == shell_path, shell).build()?;
    let shell_theme = shell_theme.map(|body| app.lowered_handler(body));
    for site in &mut sites {
      if let Some((middleware, theme)) = site_bodies.remove(&site.name) {
        site.middleware = middleware.map(|body| app.lowered_handler(body));
        site.theme = theme.map(|body| app.lowered_handler(body));
      }
    }
    let unanswered_routes: Vec<String> = config.routes.iter().filter(|declared| !app.report.routes.iter().any(|(pattern, _)| pattern == &declared.pattern)).map(|declared| declared.pattern.clone()).collect();
    for (index, _) in app.patterns.iter().enumerate() {
      let Some(plan) = app.resolver.resolve(snapfire_fsr_runtime::EntryId(index as u32), &Params::new()) else { continue };
      templates_answered(&plan, &app.runtime.evaluators, stock_templates.as_deref())?;
    }
    for plan in app.intercepts.all().chain(app.not_found.iter()) {
      templates_answered(plan, &app.runtime.evaluators, stock_templates.as_deref())?;
    }

    let styles = served_urls(unattributed(config.document.styles.clone().unwrap_or_default(), config.bundle.as_ref(), &attributed), served_bundle(&config));
    let entry = config.document.entry.as_deref().map(|entry| served_url(entry, served_bundle(&config)));
    let mut head = shell::head(
      config.document.title.literal(),
      &styles,
      import_map.as_deref(),
      &preload,
      entry.as_deref(),
    );
    head.template = config.document.title_template.as_ref().map(|template| template.literal().to_owned());
    head.head = config.document.head_meta()?.head;
    let pwa = match &config.pwa {
      Some(section) => {
        crate::pwa::head_rows(&mut head.head, &config, section, !config.dev());
        Some(crate::pwa::serve(&config, section, import_map.as_deref(), &styles, serve_client && client_minified)?)
      }
      None => None,
    };
    let font_css = assets_manifest.as_ref().map(|m| m.fonts.css.clone()).filter(|css| !css.is_empty());
    if let Some(manifest) = &assets_manifest {
      head.head.extend(asset_head_rows(manifest));
    }
    head.origin = config.origin()?;
    let dev = config.dev();
    let dev_bundle = dev.then(|| config.app.join("dist").join(crate::config::BUILD_FACTS_FILE));

    let empty_icon = config.document.head.iter().any(|t| t.get("href").is_some_and(|href| href == "data:,"));
    let script_origins: Vec<String> = app.report.scripts.iter().filter_map(|(_, src)| src.as_deref().and_then(other_origin)).collect();
    let media_origins: Vec<String> = app.report.media.iter().filter_map(|(_, src)| other_origin(src)).collect();
    let frame_origins: Vec<String> = app.report.embeds.iter().filter_map(|(_, src)| other_origin(src)).collect();
    let image_origins: Vec<String> = app.report.images.iter().filter_map(|(_, src)| other_origin(src)).chain(config.images.origins.iter().cloned()).chain(config.assets.origin.clone()).collect();
    let inline_styles: Vec<String> = app.report.styles.iter().filter_map(|(_, css)| css.clone()).collect();
    let most_deferred = app.resolver.most_deferred();
    let compose = |declared: &config::Csp| {
      let mut policy = declared.clone();
      if empty_icon {
        policy.widen("img-src", "data:");
      }
      if let Some(map) = import_map.as_deref() {
        policy.admit_inline("script-src", inline_hash(map));
      }
      policy.admit_inline("script-src", inline_hash(snapfire_fsr_runtime::stream::CAPTURE_SCRIPT_BODY));
      policy.admit_inline("script-src", inline_hash(snapfire_fsr_runtime::stream::FORM_REPLAY_SCRIPT_BODY));
      if most_deferred > 0 {
        policy.admit_inline("script-src", inline_hash(snapfire_fsr_runtime::stream::FILL_SCRIPT_BODY));
        for slot in 1..=most_deferred {
          policy.admit_inline("script-src", inline_hash(&snapfire_fsr_runtime::stream::fill_call(slot)));
        }
      }
      for origin in &script_origins {
        policy.widen("script-src", origin.clone());
      }
      for origin in &media_origins {
        policy.widen("media-src", origin.clone());
      }
      for origin in &frame_origins {
        policy.widen("frame-src", origin.clone());
      }
      for origin in &image_origins {
        policy.widen("img-src", origin.clone());
      }
      if let Some(css) = &font_css {
        policy.admit_inline("style-src", inline_hash(css));
      }
      for css in &inline_styles {
        policy.admit_inline("style-src", inline_hash(css));
      }
      // A rendered `style` attribute has no hash a boot-time policy can name,
      // and a fragment swapped in by client navigation is checked against the
      // first document's policy, so attributes are admitted on their own
      // directive; `<style>` and `<script>` stay as declared.
      if !policy.declares("style-src-attr") && (policy.declares("style-src") || policy.declares("default-src")) {
        policy.add("style-src-attr", "'unsafe-inline'");
      }
      if let Some(manifest) = &assets_manifest {
        for (directive, source) in asset_csp_sources(manifest) {
          policy.widen(directive, source);
        }
      }
      crate::bundle::Policy::new(policy)
    };
    let csp = config.document.csp.as_ref().and_then(&compose);
    let csp_report_only = config.document.csp_report_only.as_ref().and_then(&compose);
    let static_rows: Vec<(String, PathBuf)> = statics.iter().map(|s| (if s.route.is_empty() { "/".to_owned() } else { s.route.clone() }, s.dir.clone())).collect();
    let absent_statics: Vec<(String, PathBuf)> = static_rows.iter().filter(|(_, dir)| !dir.is_dir()).cloned().collect();
    crate::config::longest_route_first(&mut statics, |root| root.route.as_str());
    let public: ValueMap = public_values(&config);
    let public_in_document = self.public_in_document
      || config.public.keys().any(|key| key != crate::config::Deployment::PUBLIC_KEY)
      || config.bundle.as_ref().is_some_and(|bundle| dev || bundle.imports(&format!("{}.js", crate::config::CONFIG_MODULE_FILE)));
    let statics: Vec<StaticServed> = statics
      .into_iter()
      .map(|s| StaticServed { route: s.route, serve: ServeDir::new(&s.dir), dir: s.dir, fallback: s.fallback, earlier: s.earlier.iter().map(ServeDir::new).collect() })
      .collect();
    let static_cache = match config.server.static_max_age {
      None => Some(HeaderValue::from_static("no-cache")),
      Some(0) => None,
      Some(seconds) => HeaderValue::from_str(&format!("public, max-age={seconds}")).ok(),
    };

    let locale_rows = match &config.locales {
      Some(_) => {
        let mut rows = vec![locales.default.clone()];
        rows.extend(locales.supported.iter().filter(|t| **t != locales.default).cloned());
        rows
      }
      None => Vec::new(),
    };
    #[cfg(feature = "auth")]
    let (auth, auth_row) = {
    let prefix = config.site.as_ref().map(SiteSection::prefix).unwrap_or_default();
    let auth = match (self.identity.take(), &config.auth) {
      (Some(provider), section) => {
        let login_path = section
          .as_ref()
          .map(|s| s.login.clone())
          .unwrap_or_else(|| "/login".to_owned());
        Some((
          Mounted {
            auth: self.sign_in.auth(provider),
            login_path,
          },
          "custom".to_owned(),
        ))
      }
      (None, Some(section)) => {
        let mut built = Vec::new();
        for method in section.all_methods() {
          let (provider, name) = crate::signin::method_provider(&method, &config, &app.services, &prefix, &self.sign_in)?;
          built.push((method.name.clone(), name, provider));
        }
        let (provider, name): (Arc<dyn IdentityProvider>, String) = match (built.len(), &section.second_factor) {
          (1, _) => {
            let (_, name, provider) = built.remove(0);
            (provider, name)
          }
          (_, Some(second)) => {
            let at = built.iter().position(|(own, _, _)| own == second).ok_or_else(|| HostError::Value("auth.second_factor".to_owned(), second.clone()))?;
            let (_, _, then) = built.remove(at);
            let names: Vec<String> = built.iter().map(|(own, _, _)| own.clone()).collect();
            let first = built.into_iter().fold(snapfire_fsr_auth::Methods::new(), |methods, (own, _, provider)| methods.method(own, provider));
            (Arc::new(snapfire_fsr_auth::Sequence::new(Arc::new(first), then)), format!("methods {} then {second}", names.join(", ")))
          }
          _ => {
            let names: Vec<String> = built.iter().map(|(own, _, _)| own.clone()).collect();
            let methods = built.into_iter().fold(snapfire_fsr_auth::Methods::new(), |methods, (own, _, provider)| methods.method(own, provider));
            (Arc::new(methods), format!("methods {}", names.join(", ")))
          }
        };
        Some((
          Mounted {
            auth: self.sign_in.auth(provider),
            login_path: section.login.clone(),
          },
          name,
        ))
      }
      (None, None) => None,
    };
    let auth_row = auth
      .as_ref()
      .map(|(mounted, name)| (name.clone(), mounted.login_path.clone()));
    let auth = auth.map(|(mounted, _)| mounted);
    if let Some(mounted) = &auth {
      refresh.bind(mounted.auth.provider().clone());
    }
    (auth, auth_row)
    };
    #[cfg(not(feature = "auth"))]
    let auth_row: Option<(String, String)> = match &config.auth {
      Some(_) => return Err(HostError::Config(config.config_dir(), "[auth] needs the host's `auth` feature".to_owned())),
      None => None,
    };
    let signs_in = auth_row.is_some();
    let crawl = match (&config.crawl, config.origin()?) {
      (Some(section), Some(origin)) => {
        Some(crawl::Crawl::new(section, &origin, config.site.as_ref().map(|site| site.at.as_str()), signs_in))
      }
      _ => None,
    };
    let report = HostReport {
      app: app.report.clone(),
      unanswered_routes,
      http2: self.http2.unwrap_or(config.server.http2),
      tls: config.server.tls.as_ref().map(|section| {
        let (cert, key) = section.files(&config.root);
        TlsReport {
          cert,
          key,
          alpn: section
            .alpn
            .clone()
            .unwrap_or_else(|| default_alpn(self.http2.unwrap_or(config.server.http2))),
          reload: (section.reload != "none").then(|| section.reload.clone()),
        }
      }),
      services: service_rows,
      session: (config.session.store == "service").then(|| config.session.client.clone().unwrap_or_default()),
      cached: app
        .services
        .data_cache()
        .map(|cache| {
          cache
            .policies()
            .into_iter()
            .map(|(method, f)| {
              let mut policy = format!("ttl {} {}", f.ttl, f.scope.as_str());
              if let Some(stale) = &f.stale {
                policy.push_str(&format!(", stale {stale}"));
              }
              if !f.tags.is_empty() {
                policy.push_str(&format!(" [{}]", f.tags.join(", ")));
              }
              (method, policy)
            })
            .collect()
        })
        .unwrap_or_default(),
      writers: app
        .services
        .data_cache()
        .map(|cache| {
          cache
            .writers()
            .into_iter()
            .map(|(method, tags)| (method, format!("[{}]", tags.join(", "))))
            .collect()
        })
        .unwrap_or_default(),
      shared: app.services.data_cache().map(shared_tags).unwrap_or_default(),
      statics: static_rows,
      absent_statics,
      client: serve_client.then(|| (client::ROUTE, client::FILES.len(), client::bytes(client_minified), client_minified)),
      prerender: prerendered.clone(),
      prerender_stale,
      warmed: warmed_count,
      rendered: rendered_count,
      cache: cache_row,
      dev,
      locales: locale_rows,
      hosts: config.server.hosts.iter().map(|h| h.to_lowercase()).collect(),
      origin: config.origin()?,
      catalogs: catalog_rows,
      crawl: crawl.as_ref().map(|crawl| CrawlReport {
        robots: config.crawl.as_ref().and_then(|c| c.robots.clone()).filter(|_| config.site.is_none()),
        sitemap: crawl.sitemap_path().map(str::to_owned),
        unlisted: app
          .report
          .routes
          .iter()
          .map(|(pattern, _)| pattern)
          .filter(|pattern| snapfire_fsr_core::pattern::has_params(pattern) && !app.paths.contains_key(*pattern))
          .cloned()
          .collect(),
      }),
      pwa: config.pwa.as_ref().map(|section| crate::report::PwaReport::of(&config, section)),
      auth: auth_row,
      bearer: bearer_rows,
      extensions: extension_rows,
      site: config.site.as_ref().map(|s| (s.name.clone(), s.at.clone())),
      sites: site_reports,
      import_map_csp: import_map.as_deref().map(inline_hash),
      csp: csp.as_ref().and_then(|p| p.header().to_str().ok()).map(str::to_owned),
      csp_report_only: csp_report_only.as_ref().and_then(|p| p.header().to_str().ok()).map(str::to_owned),
      config: config.sources.clone(),
      inferred: config.inferred.clone(),
      public: config.public.iter().map(|(k, v)| (k.clone(), v.to_string())).collect(),
      ignored: config.ignored.clone(),
    };
    let scripts = |key: &str| config.fonts.faces.get(key).map(|entry| entry.scripts.clone()).unwrap_or_default();
    let cards = match app.images.is_empty() {
      true => None,
      false => Some(crate::card::Cards::new(&config.app, config.bundle.as_ref().map(|bundle| bundle.dir.as_path()), assets_manifest.as_ref(), &scripts).map_err(|why| HostError::Config(config.sources.first().cloned().unwrap_or_else(|| config.root.clone()), why))?.with_sites(&site_apps).with_origins(config.images.origins.iter().cloned().chain(config.assets.origin.clone()).collect())),
    };
    for (key, path) in [("health", &config.server.health), ("ready", &config.server.ready)] {
      if !path.is_empty() && taken.iter().any(|pattern| pattern == path) {
        return Err(HostError::Config(
          config.config_dir(),
          format!("route {path} is also `server.{key}`; set `server.{key}` to another path or to \"\" to turn the probe off"),
        ));
      }
    }
    let tools = {
      let tools = crate::tools::read_tools(&config.app).map_err(|why| HostError::Config(config.app.join(crate::tools::TOOLS_FILE), why))?;
      let name = config.tools.name.clone().or_else(|| config.desktop.as_ref().and_then(|d| d.name.clone())).unwrap_or_else(|| "fsr".to_owned());
      let version = config.desktop.as_ref().and_then(|d| d.version.clone()).unwrap_or_else(|| "0.0.0".to_owned());
      let guide = crate::tools::read_guide(&config.app).map_err(|why| HostError::Config(config.app.join(crate::tools::TOOLS_FILE), why))?;
      let server = crate::tools::Server::new(tools, app.natives.clone(), name, version, config.tools.instructions.clone()).in_window(config.desktop.is_some()).with_guide(guide);
      (server, crate::tools::Http::of(&config.tools))
    };
    Ok((
      Tables {
        app,
        head: Arc::new(head),
        title: config.document.title.clone(),
        title_template: config.document.title_template.clone(),
        public,
        public_in_document,
        origin: config.origin()?,
        dev_bundle,
        styles,
        sheets,
        statics,
        favicon: config.favicon.clone(),
        static_cache,
        hashed_names,
        pwa,
        client: serve_client,
        client_minified,
        csp,
        csp_report_only,
        trace_expose: trace_paths(&config, |t| &t.expose)?,
        trace_inline: trace_paths(&config, |t| &t.inline)?,
        trace_report: trace_paths(&config, |t| &t.report)?,
        health: Some(config.server.health.clone()).filter(|p| !p.is_empty()),
        ready: Some(config.server.ready.clone()).filter(|p| !p.is_empty()),
        held: prerendered.as_deref().filter(|_| !prerender_stale).map(prerender::Held::read).unwrap_or_default(),
        prerendered,
        cards,
        build,
        prerender_current: std::sync::atomic::AtomicBool::new(!prerender_stale),
        warm,
        renders,
        locales,
        catalogs,
        page_messages,
        #[cfg(feature = "auth")]
        auth,
        site_roots: config.site.iter().map(|site| site.at.clone()).chain(sites.iter().map(|site| site.at.clone())).collect(),
        sites,
        crawl,
        probes,
        report: Arc::new(report),
        tools,
        theme: shell_theme,
        themes,
      },
      config,
    ))
  }
}

/// Every `@` tag in the cache's policies and writers, each with the methods
/// cached under it and the methods that drop it, in tag order.
fn shared_tags(cache: &snapfire_fsr_service::DataCache) -> Vec<(String, Vec<String>, Vec<String>)> {
  let mut by_tag: std::collections::BTreeMap<String, (Vec<String>, Vec<String>)> = Default::default();
  for (method, freshness) in cache.policies() {
    for tag in freshness.tags.iter().filter(|tag| tag.starts_with('@')) {
      by_tag.entry(tag.clone()).or_default().0.push(method.clone());
    }
  }
  for (method, tags) in cache.writers() {
    for tag in tags.iter().filter(|tag| tag.starts_with('@')) {
      by_tag.entry(tag.clone()).or_default().1.push(method.clone());
    }
  }
  by_tag.into_iter().map(|(tag, (cached, dropped))| (tag, cached, dropped)).collect()
}

/// The `[session]` settings as one string, compared across a reload.
pub(crate) fn session_shape(config: &Config) -> String {
  let s = &config.session;
  format!(
    "{} {:?} {} {} {} {:?}",
    s.store, s.client, s.ttl, s.secure, s.csrf, s.capacity
  )
}

/// What a trace token signs. The prefix keeps a token from verifying as any
/// other value the same ring signs, a session id among them.
pub(crate) fn trace_token_input(id: u64) -> String {
  format!("fsr.trace:{id}")
}

/// Paths written as route patterns, `/docs` or `/docs/{*rest}`, as `trace.expose` and `trace.inline` list them.
#[derive(Default)]
pub(crate) struct PathSet(Option<matchit::Router<()>>);

impl PathSet {
  pub(crate) fn new(patterns: &[String]) -> Result<Self, matchit::InsertError> {
    if patterns.is_empty() {
      return Ok(Self(None));
    }
    let mut router = matchit::Router::new();
    for pattern in patterns {
      router.insert(pattern.as_str(), ())?;
    }
    Ok(Self(Some(router)))
  }

  pub(crate) fn is_empty(&self) -> bool {
    self.0.is_none()
  }

  pub(crate) fn contains(&self, path: &str) -> bool {
    self.0.as_ref().is_some_and(|router| router.at(path).is_ok())
  }
}

fn trace_paths(config: &Config, list: impl Fn(&crate::config::TraceSection) -> &Vec<String>) -> Result<PathSet, HostError> {
  let patterns = config.trace.as_ref().map(&list).map(Vec::as_slice).unwrap_or_default();
  PathSet::new(patterns).map_err(|e| HostError::Config(config.config_dir(), format!("trace: {e}")))
}

/// Adds to each of `statics` the same route's directory in every one of `earlier` whose configuration loads, for the routes `takes` accepts. A version whose configuration does not load adds nothing: its files were only ever a fallback.
fn add_earlier(statics: &mut [StaticRootResolved], earlier: &[PathBuf], takes: impl Fn(&str) -> bool) {
  for dir in earlier {
    let Ok(config) = Loader::at(dir).config() else { continue };
    for root in &config.statics {
      let route = root.route.trim_end_matches('/');
      if !takes(route) {
        continue;
      }
      if let Some(current) = statics.iter_mut().find(|s| s.route == route) {
        current.earlier.push(config.resolve(&root.dir));
      }
    }
  }
}

pub(crate) fn placeholder_session_key(config: &Config) -> HostError {
  HostError::Config(
    config.config_dir(),
    "`session.key` is still the placeholder; set C5_SESSION__KEY or replace it with a generated key".to_owned(),
  )
}

pub(crate) fn missing_session_key(config: &Config) -> HostError {
  HostError::Config(
    config.config_dir(),
    "`session.key` is not set outside development; set C5_SESSION__KEY or write it in a configuration file the host reads".to_owned(),
  )
}

/// Refuses a plan a body of which reads, with `env`, a variable the environment does not hold, naming each.
pub(crate) fn missing_env(manifest: &Manifest) -> Result<(), HostError> {
  let mut read: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
  manifest.clone().visit_exprs_mut(&mut |expr| {
    if let snapfire_fsr_ir::ast::Expr::Ext { module, name, args } = expr {
      if let Some(variable) = snapfire_fsr_ir::std::env::variable(module, name, args) {
        read.insert(variable.to_owned());
      }
    }
  });
  let missing: Vec<String> = read.into_iter().filter(|variable| std::env::var(variable).is_err()).map(|variable| format!("`{variable}`")).collect();
  match missing.is_empty() {
    true => Ok(()),
    false => Err(HostError::MissingEnv(missing.join(", "))),
  }
}

/// `[public]` from the configuration as the values a body reads.
fn public_values(config: &Config) -> ValueMap {
  let mut fields = snapfire_fsr_core::Fields::default();
  for (key, value) in &config.public {
    fields.insert(key.clone(), value.to_value());
  }
  fields.into()
}

/// `session.key` first, then `session.previous_keys` in order.
pub(crate) fn session_keys(config: &Config) -> Vec<Vec<u8>> {
  config
    .session
    .key
    .iter()
    .chain(config.session.previous_keys.iter())
    .map(|k| k.expose().as_bytes().to_vec())
    .collect()
}

/// The origin a script row's or a media element's `src` loads from, `https://host[:port]`,
/// when it names another one. A path on the document's own origin needs
/// nothing a policy with `'self'` does not already have.
pub(crate) fn other_origin(src: &str) -> Option<String> {
  let rest = src.strip_prefix("https://").map(|r| ("https", r)).or_else(|| src.strip_prefix("http://").map(|r| ("http", r)))?;
  let host = rest.1.split(['/', '?', '#']).next().filter(|host| !host.is_empty())?;
  Some(format!("{}://{host}", rest.0))
}

/// Each route segment module's stylesheets that `bundle` holds by the URL the host serves them
/// at, with the bundle-relative path of every sheet some segment links. A sheet the bundle does
/// not hold is a component with no style block.
fn route_sheets(rows: &[snapfire_fsr_plan::ModuleSheets], bundle: Option<&config::Bundle>, served: Option<&config::Bundle>) -> (HashMap<String, Vec<String>>, std::collections::HashSet<String>) {
  let mut by_module = HashMap::new();
  let mut attributed = std::collections::HashSet::new();
  let Some(bundle) = bundle else { return (by_module, attributed) };
  for row in rows {
    let held: Vec<&String> = row.sheets.iter().filter(|sheet| bundle.outputs.contains(*sheet)).collect();
    if held.is_empty() {
      continue;
    }
    attributed.extend(held.iter().map(|sheet| (*sheet).clone()));
    by_module.insert(row.module.clone(), held.into_iter().map(|sheet| served_url(&format!("{}/{sheet}", bundle.route), served)).collect());
  }
  (by_module, attributed)
}

/// The document's stylesheets less each component sheet a route segment links on its own documents.
fn unattributed(styles: Vec<String>, bundle: Option<&config::Bundle>, attributed: &std::collections::HashSet<String>) -> Vec<String> {
  let Some(bundle) = bundle else { return styles };
  let linked: std::collections::HashSet<String> = bundle.styles.iter().filter(|style| attributed.contains(*style)).map(|style| format!("{}/{style}", bundle.route)).collect();
  styles.into_iter().filter(|url| !linked.contains(url)).collect()
}

/// Spawns a stale memo entry's refresh on the tokio runtime the host serves from.
struct TokioSpawn;

impl snapfire_fsr_runtime::Spawn for TokioSpawn {
  fn spawn(&self, work: futures_util::future::BoxFuture<'static, ()>) -> bool {
    match tokio::runtime::Handle::try_current() {
      Ok(handle) => {
        handle.spawn(work);
        true
      }
      Err(_) => false,
    }
  }
}
