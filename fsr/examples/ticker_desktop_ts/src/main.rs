use std::sync::Arc;

use snapfire_fsr_desktop::Desktop;
use snapfire_fsr_host::Host;
use ticker_desktop_ts::{COUNTING, Ticker, almanac};

/// Inside `Ticker.app` the host is opened in a window and its pages are served over `app://`, where the window carries the socket and the live topic. Anywhere else it serves over HTTP for a browser, where they are a WebSocket and an event stream. `--verbose` prints each request and each word a page says it showed.
fn main() -> Result<(), Box<dyn std::error::Error>> {
  let verbose = std::env::args().any(|arg| arg == "--verbose");
  let ticker = Arc::new(Ticker::new(verbose));
  let hearing = ticker.clone();
  let builder = Host::from(snapfire_fsr_desktop::loader(env!("CARGO_MANIFEST_DIR"))?)?;
  let desktop = Desktop::from_config(builder.config()).log(verbose);
  let host = Arc::new(builder.services_over(almanac(ticker.clone(), COUNTING)).socket(move |who, on| hearing.on(who, on)).build()?);
  let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
  runtime.spawn(ticker.run(host.clone()));

  if snapfire_fsr_desktop::packaged_name().is_some() {
    desktop.run_on(host, runtime.handle().clone())?;
    return Ok(());
  }

  let listen = host.listen().to_owned();
  println!("ticker on http://{listen}/");
  runtime.block_on(host.serve(&listen))?;
  Ok(())
}
