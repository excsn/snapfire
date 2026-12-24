use std::path::Path;
use std::sync::Arc;

use ops_console_react_ts::backend;
use snapfire_fsr_host::Host;

/// One application, three servers: the fleet and identity services the
/// browser never talks to and the FSR host it does. Everything under `app/` is TypeScript the build
/// lowers; there is no Rust route here at all.
#[actix_web::main]
async fn main() -> std::io::Result<()> {
  // Events out to fibre_logging's appenders, spans kept for `/__fsr/traces`.
  let logging = Path::new(env!("CARGO_MANIFEST_DIR")).join("fibre_logging.yaml");
  let (traces, _logging, why) = snapfire_fsr_host::trace::observe(&logging);
  if let Some(why) = why {
    eprintln!("logging disabled: {why}");
  }

  let fleet_addr = ("127.0.0.1", 32091);
  let identity_addr = ("127.0.0.1", 32092);
  let console_addr = ("127.0.0.1", 32090);

  let host = Host::from(env!("CARGO_MANIFEST_DIR"))
    .and_then(|builder| ops_console_react_ts::ext::register(builder.traces(traces)).build())
    .map_err(std::io::Error::other)?;
  let host = Arc::new(host);

  if std::env::args().any(|arg| arg == "--prerender") {
    let out = host.report().prerender.clone().ok_or_else(|| std::io::Error::other("server.prerender is not configured"))?;
    for (pattern, file) in host.prerender(&out).await.map_err(std::io::Error::other)? {
      println!("{pattern:<22} {}", file.display());
    }
    return Ok(());
  }

  print!("{}", host.report());
  println!("fleet backend on http://{}:{}/agents", fleet_addr.0, fleet_addr.1);
  println!("identity service on http://{}:{}/sessions", identity_addr.0, identity_addr.1);
  println!("ops console on http://{}:{}/", console_addr.0, console_addr.1);

  // Only the console stops on a signal, so it can turn `/ready` to 503 and
  // drain; the process ends when it does.
  let backends = futures_util::future::try_join(
    backend::fleet::serve(backend::fleet::Fleet::seed(), fleet_addr),
    backend::identity::serve(backend::identity::Identity::seed(), identity_addr),
  );
  let console = snapfire_fsr_host::actix::serve(host, console_addr);
  futures_util::pin_mut!(backends, console);
  match futures_util::future::select(console, backends).await {
    futures_util::future::Either::Left((served, _)) => served,
    futures_util::future::Either::Right((backends, _)) => backends.map(|_| ()),
  }
}
