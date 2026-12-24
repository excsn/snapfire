use std::sync::Arc;
use std::time::Duration;

use cache_components_ts::backend;
use snapfire_fsr_host::Host;

#[tokio::main]
async fn main() -> std::io::Result<()> {
  let logging = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fibre_logging.yaml");
  let (traces, _logging, why) = snapfire_fsr_host::trace::observe(&logging);
  if let Some(why) = why {
    eprintln!("logging disabled: {why}");
  }
  let pause = Duration::from_millis(std::env::var("CACHE_QUOTE_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(800));
  let (catalog, _runs) = backend::catalog(pause);
  let host = Host::from(env!("CARGO_MANIFEST_DIR"))
    .map(|b| b.traces(traces))
    .map(|builder| builder.services_over(catalog))
    .and_then(|builder| builder.build())
    .map_err(std::io::Error::other)?;
  let host = Arc::new(host);
  if let Some(out) = host.report().prerender.clone() {
    host.prerender(&out).await.map_err(std::io::Error::other)?;
  }
  print!("{}", host.report());
  let listen = host.listen().to_owned();
  println!("cache components on http://{listen}/");
  host.serve(&listen).await
}
