use futures_util::stream;
use snapfire_fsr_core::{Data, ModuleId, Node, SlotName, Value};
use snapfire_fsr_runtime::{Chunk, Evaluator, Head, NodeChunks};

/// The document around a client-rendered route: doctype, the head slot, the
/// mount point, the content slot. It emits no application markup. The
/// `locale` prop the assembler injects becomes `lang`, in its BCP 47
/// spelling and `data-sf-locale`, in the application's. `[store] slot_order`
/// rides on the element as `data-sf-slot-order`, a JSON array, so the
/// browser store merges by the rule the server rendered by. More than one
/// supported locale rides as `data-sf-locales`, the tags with a space
/// between them, which the browser's `useLocales()` answers.
#[derive(Default)]
#[non_exhaustive]
pub struct DocumentShell {
  pub slot_order: Vec<String>,
  pub locales: Vec<String>,
}

impl Evaluator for DocumentShell {
  fn evaluate(&self, _module: &ModuleId, props: &Data) -> NodeChunks {
    let tag = match props.get("locale") {
      Some(Value::Str(tag)) => tag.to_string(),
      _ => snapfire_fsr_core::context::DEFAULT_LOCALE.to_owned(),
    };
    let slot_order = match self.slot_order.is_empty() {
      true => String::new(),
      false => format!(" data-sf-slot-order=\"{}\"", escape(&serde_json::to_string(&self.slot_order).expect("strings serialize"))),
    };
    let locales = match self.locales.len() {
      0 | 1 => String::new(),
      _ => format!(" data-sf-locales=\"{}\"", escape(&self.locales.join(" "))),
    };
    let open = format!(
      "<!doctype html><html lang=\"{}\" data-sf-locale=\"{}\"{locales}{slot_order}><head>",
      escape(&tag.replace('_', "-")),
      escape(&tag)
    );
    Box::pin(stream::iter([
      Ok(Chunk::Node(Node::raw(open))),
      Ok(Chunk::Slot(SlotName("head".into()))),
      Ok(Chunk::Node(Node::raw("</head><body><div id=\"app\">"))),
      Ok(Chunk::Slot(SlotName("content".into()))),
      Ok(Chunk::Node(Node::raw("</div></body></html>"))),
    ]))
  }

  fn reads_csrf(&self, _module: &ModuleId) -> bool {
    false
  }
}

/// What the head slot carries: the stylesheets, the inlined import map, the
/// preload links and the entry module, built once at boot, with the configured
/// title as the default a route's `meta` overrides. The preload links sit after
/// the import map, since a bare specifier in one resolves through the other.
pub fn head(title: &str, styles: &[String], import_map: Option<&str>, preload: &[String], entry: Option<&str>) -> Head {
  let mut head = String::new();
  head.push_str("<meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">");
  for href in styles {
    head.push_str("<link rel=\"stylesheet\" href=\"");
    head.push_str(&escape(href));
    head.push_str("\">");
  }
  if let Some(map) = import_map {
    head.push_str("<script type=\"importmap\">");
    head.push_str(map);
    head.push_str("</script>");
  }
  for href in preload {
    head.push_str("<link rel=\"modulepreload\" href=\"");
    head.push_str(&escape(href));
    head.push_str("\">");
  }
  if let Some(entry) = entry {
    head.push_str("<script type=\"module\" src=\"");
    head.push_str(&escape(entry));
    head.push_str("\"></script>");
  }
  let version = format!("{:016x}", xxhash_rust::xxh3::xxh3_64(head.as_bytes()));
  head.push_str("<meta name=\"sf-version\" content=\"");
  head.push_str(&version);
  head.push_str("\">");
  let mut built = Head::new(title, Node::raw(head));
  built.version = Some(version);
  built
}

/// The request's trace token, which a page script reads to fetch the trace of
/// the request that served it.
pub fn trace_meta(trace_id: &[u8]) -> String {
  let id: String = trace_id.iter().map(|byte| format!("{byte:02x}")).collect();
  format!("<meta name=\"sf-trace\" content=\"{id}\">")
}

pub fn request_meta(token: &str) -> String {
  format!("<meta name=\"sf-request\" content=\"{}\">", escape(token))
}

/// The route pattern that served this page, which telemetry groups by since a URL can hold anything.
pub fn route_meta(pattern: &str) -> String {
  format!("<meta name=\"sf-route\" content=\"{}\">", escape(pattern))
}

/// `[public]` as the browser's `@snapfire/fsr/config` reads it: the values in the payload's tagged JSON, `<` escaped so the text cannot close the script.
pub fn public_config(values: &snapfire_fsr_core::ValueMap) -> String {
  let json = snapfire_fsr_payload::script_json(&snapfire_fsr_payload::value_to_json(&snapfire_fsr_core::Value::Map(values.clone())));
  format!("<script type=\"application/json\" id=\"sf-config\">{json}</script>")
}

/// One preload link a mounted site adds to a document on its own routes, for
/// a module of its own bundle that the shell's links do not already cover.
pub fn preload_link(href: &str) -> String {
  format!("<link rel=\"modulepreload\" href=\"{}\">", escape(href))
}

/// The entry script a mounted site adds to a document on its own routes. Its
/// stylesheets are `Head::styles` instead, since a payload navigation has to
/// add and remove them and cannot do that to raw markup.
pub fn site_entry(entry: &str) -> String {
  format!("<script type=\"module\" src=\"{}\"></script>", escape(entry))
}

/// Lists each Content-Security-Policy violation in a development document: what
/// was blocked or only reported, the directive, where it came from and the
/// `[document.csp]` or `[document.csp_report_only]` key that would admit it.
/// A violation from a browser extension is counted rather than listed. The
/// panel's styles are set through CSSOM, which no policy restricts.
const CSP_WATCH: &str = r#"(function(){var seen={},list=[],ext=0,box;function table(e){return e.disposition==="report"?"csp_report_only":"csp"}function foreign(e){var f=(e.sourceFile||"")+" "+(e.blockedURI||"");return /(moz|chrome|safari-web)-extension:/.test(f)||/^[0-9a-f]{8}-[0-9a-f]{4}-/.test(e.sourceFile||"")}function what(e){var b=e.blockedURI||"";if(b==="inline")return "an inline "+(/^style/.test(e.effectiveDirective)?"style":"script");if(b==="eval")return "eval";try{return new URL(b).origin}catch(x){return b}}function sources(e,d){var found=null;(e.originalPolicy||"").split(";").forEach(function(part){var w=part.trim().split(/\s+/);if(w[0]===d)found=w.slice(1).filter(function(v){return !/^'(sha256|sha384|sha512|nonce)-/.test(v)})});return found}function fix(e){var d=(e.effectiveDirective||"").replace(/-(elem|attr)$/,""),b=e.blockedURI||"",k="[document."+table(e)+"]",add=b==="inline"?null:b==="eval"?"'unsafe-eval'":what(e),own=sources(e,d),fallback=sources(e,"default-src");if(b==="inline")return "move it into a file the page loads or add its hash to "+d+" in "+k;if(own)return (b==="eval"?"stop calling eval or a":"a")+"dd \""+add+"\" to "+d+" in "+k;var list=(fallback||[]).concat([add]).map(function(v){return JSON.stringify(v)}).join(", ");return "add "+d+" = ["+list+"] to "+k+(fallback?", which carries over what default-src allowed":"")}function draw(){if(!document.body||!list.length)return;if(!box){box=document.createElement("pre");box.id="sf-dev-csp";box.style.cssText="position:fixed;top:8px;right:8px;max-width:min(560px,calc(100vw - 16px));max-height:40vh;overflow:auto;margin:0;padding:10px 12px;background:#1f1a0e;color:#ffe9b8;border:1px solid #6b5520;border-radius:8px;font:12px/1.5 ui-monospace,monospace;white-space:pre-wrap;z-index:2147483646;cursor:pointer";box.title="Click to hide";box.onclick=function(){box.remove();box=null;seen={};list=[];ext=0};document.body.appendChild(box)}var blocked=list.some(function(e){return e.disposition!=="report"}),t="fsr dev: the content security policy "+(blocked?"blocked":"would block")+" "+list.length+(list.length===1?" thing":" things")+"\n";list.forEach(function(e){t+="\n"+(e.disposition==="report"?"reported ":"blocked  ")+what(e)+" ("+e.effectiveDirective+")"+(e.sourceFile?" at "+e.sourceFile+(e.lineNumber?":"+e.lineNumber:""):"")+"\n  "+fix(e)+"\n"});if(ext)t+="\n"+ext+" more from browser extensions, which are not this application";box.textContent=t}addEventListener("securitypolicyviolation",function(e){if(foreign(e)){ext++}else{var id=[e.disposition,e.effectiveDirective,e.blockedURI,e.sourceFile,e.lineNumber].join(" ");if(seen[id])return;seen[id]=1;list.push(e)}draw()});document.addEventListener("DOMContentLoaded",draw)})();"#;

/// The live-refresh script a development document carries, with the bundle
/// id the document was rendered against. Every event names the bundle the
/// server sees now: a different one reloads, since the page's modules
/// changed; the same one re-links the stylesheets and asks the client
/// library to refresh the route in place or reloads when no client library
/// is on the page. Every event also names the document's stylesheets: one
/// added to or removed from the list the page holds is linked or unlinked in
/// place. Any other change to the list reloads. An event naming the boot and generation the page last
/// heard does nothing, so a fresh load and a reconnect to the same server
/// with nothing new do not refresh. A reconnect after a restart or after
/// a build it missed does.
/// The stream closes on `pagehide` and reopens when the page comes back from
/// the back-forward cache: a cached page holding it open keeps a connection
/// to the dev server, and a few of those stall the next navigation behind
/// the browser's per-host limit.
pub fn dev_script(bundle: &str, styles: &[String], nonce: Option<&str>) -> String {
  let nonce = nonce.map(|n| format!(" nonce=\"{}\"", escape(n))).unwrap_or_default();
  let styles = serde_json::to_string(styles).unwrap_or_else(|_| "[]".to_owned()).replace("</", "<\\/");
  format!(
    "<script{nonce}>{CSP_WATCH}(function(){{if(typeof EventSource===\"undefined\")return;var b=\"{}\",st={styles},seen,s;function at(h){{var p=new URL(h,location.href).pathname;return Array.prototype.find.call(document.querySelectorAll(\"link[rel=stylesheet]\"),function(l){{return new URL(l.href).pathname===p}})}}function plan(n){{if(n.join(\"\\n\")===st.join(\"\\n\"))return function(){{}};if(Math.abs(n.length-st.length)!==1)return null;var add=n.length>st.length,small=add?st:n,big=add?n:st,i=0;while(i<small.length&&small[i]===big[i])i++;if(small.slice(i).join(\"\\n\")!==big.slice(i+1).join(\"\\n\"))return null;var h=big[i];return function(){{st=n;if(!add){{var o=at(h);if(o)o.remove();return}}var l=document.createElement(\"link\"),p=i>0&&at(n[i-1]),q=!p&&i+1<n.length&&at(n[i+1]);l.rel=\"stylesheet\";l.href=h;if(p)p.after(l);else if(q)q.before(l);else document.head.appendChild(l)}}}}function shown(m){{var o=document.getElementById(\"sf-dev-error\");if(!m){{if(o)o.remove();return}}if(!o){{o=document.createElement(\"pre\");o.id=\"sf-dev-error\";o.setAttribute(\"style\",\"position:fixed;inset:auto 0 0 0;max-height:50vh;overflow:auto;margin:0;padding:12px 16px;background:#2b0f0f;color:#ffd7d7;font:12px/1.5 ui-monospace,monospace;white-space:pre-wrap;z-index:2147483647\");document.body.appendChild(o)}}o.textContent=\"fsr dev: the last build was refused\\n\\n\"+m}}var hid;function typed(m){{var o=document.getElementById(\"sf-dev-types\");if(!m||m===hid){{if(o)o.remove();return}}if(!o){{o=document.createElement(\"div\");o.id=\"sf-dev-types\";o.setAttribute(\"style\",\"position:fixed;inset:auto 0 0 auto;max-width:60vw;max-height:40vh;overflow:auto;padding:8px 12px;background:#2b2410;color:#ffe9b8;border:1px solid #6b5520;font:12px/1.5 ui-monospace,monospace;white-space:pre-wrap;z-index:2147483646\");var c=document.createElement(\"button\");c.type=\"button\";c.textContent=\"dismiss\";c.setAttribute(\"style\",\"float:right;margin-left:12px;background:none;border:1px solid #6b5520;color:inherit;font:inherit;cursor:pointer\");c.onclick=function(){{hid=o.dataset.text;o.remove()}};var t=document.createElement(\"div\");o.append(c,t);document.body.appendChild(o)}}o.dataset.text=m;o.lastChild.textContent=\"fsr dev: type errors in the last build\\n\\n\"+m}}function open(){{var w=window.__sfDesktop;s=w&&w.events?w.events(\"/__fsr/events\"):new EventSource(\"/__fsr/events\");s.onmessage=function(e){{var d={{}};try{{d=JSON.parse(e.data)}}catch(x){{}}shown(d.error);typed(d.types);if(d.error)return;if(d.bundle&&d.bundle!==b)return location.reload();var k=d.boot+\":\"+d.generation;if(seen===undefined||seen===k){{seen=k;return}}seen=k;var p=Array.isArray(d.styles)?plan(d.styles):function(){{}};if(!p)return location.reload();var o=Array.prototype.slice.call(document.querySelectorAll(\"link[rel=stylesheet]\"));p();document.querySelectorAll(\"link[rel=stylesheet]\").forEach(function(l){{if(o.indexOf(l)<0)return;var u=new URL(l.href);u.searchParams.set(\"__sf\",Date.now());l.href=u.href}});var f=window.__sf&&window.__sf.refresh;f?f():location.reload()}}}}open();addEventListener(\"pagehide\",function(){{s.close()}});addEventListener(\"pageshow\",function(e){{if(e.persisted)open()}})}})()</script>",
    escape(bundle)
  )
}

/// The canonical link a prefixed request for the default locale carries, so
/// `/en_US/about` and `/about` are one page to a crawler. A crawler reads the
/// href as an absolute URL only, so `document.origin` goes in front of it when
/// the deployment names one.
pub fn canonical(origin: Option<&str>, path: &str) -> String {
  let href = match origin {
    Some(origin) => format!("{origin}{path}"),
    None => path.to_owned(),
  };
  format!("<link rel=\"canonical\" href=\"{}\">", escape(&href))
}

pub(crate) fn escape(text: &str) -> String {
  text
    .replace('&', "&amp;")
    .replace('<', "&lt;")
    .replace('>', "&gt;")
    .replace('"', "&quot;")
}

/// The locale's message catalog, embedded for the client's `t`: a JSON
/// script the boot adopts, `</` escaped so no message can close it.
pub fn catalog_script(tag: &str, json: &str) -> String {
  format!(
    "<script type=\"application/json\" data-sf-i18n=\"{}\">{}</script>",
    escape(tag),
    json.replace("</", "<\\/")
  )
}
