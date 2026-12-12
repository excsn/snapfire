use std::sync::Arc;

use snapfire_fsr_desktop::Desktop;
use snapfire_fsr_host::Host;
use ticker_desktop_ts::{COUNTING, Ticker, Tools, almanac};

/// Inside `Ticker.app` the host is opened in a window and its pages are served over `app://`, where the window carries the socket and the live topic. Anywhere else it serves over HTTP for a browser, where they are a WebSocket and an event stream. `--verbose` prints each request and each word a page says it showed.
///
/// `--mcp` serves the tools to an AI client over standard input and output, `tools` lists them and `call <tool>` calls one.
fn main() -> Result<(), Box<dyn std::error::Error>> {
  let verbose = std::env::args().any(|arg| arg == "--verbose");
  let ticker = Arc::new(Ticker::new(verbose));
  let hearing = ticker.clone();
  let builder = Host::from(snapfire_fsr_desktop::loader(env!("CARGO_MANIFEST_DIR"))?)?;
  let desktop = Desktop::from_config(builder.config()).log(verbose);
  let host = Arc::new(builder.services_over(almanac(ticker.clone(), COUNTING)).native("ticker", Arc::new(Tools::new(ticker.clone()))).socket(move |who, on| hearing.on(who, on)).build()?);
  let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;

  let args: Vec<String> = std::env::args().skip(1).filter(|arg| arg != "--verbose").collect();
  match args.first().map(String::as_str) {
    Some("--mcp") => {
      runtime.block_on(host.serve_mcp_stdio())?;
      return Ok(());
    }
    Some("tools" | "call") => {
      match runtime.block_on(snapfire_fsr_host::tools::command(&host.tools(), &args)) {
        Ok(text) => println!("{}", text.trim_end()),
        Err(why) => {
          eprintln!("{why}");
          std::process::exit(1);
        }
      }
      return Ok(());
    }
    _ => {}
  }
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
