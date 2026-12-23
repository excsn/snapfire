use std::collections::HashMap;

use futures_util::stream::{self, FuturesUnordered, Stream, StreamExt};
use serde_json::{Value as Json, json};
use snapfire_fsr_core::Node;
use snapfire_fsr_payload::{FORMAT_VERSION, HtmlSession, escape_key, node_to_row_json};

use crate::assembler::{Assembly, PendingResolution};
use crate::meta::{HeadEl, Meta};
use crate::segments::SegmentInfo;
use crate::store::Contribution;

/// Installed once, ahead of the first fill. Each fill's data rides in an inert JSON block beside it, so the executable text is this and `__sfFill(n)` alone, which a policy names by hash. `__sfFill` takes the block's seed, moves the resolved template into its slot, hands the boot runtime the segments inside it and applies its head.
pub const FILL_SCRIPT_BODY: &str = "function __sfFill(n){var d=document.querySelector('script[data-sf-fill-data=\"'+n+'\"]'),j=d?JSON.parse(d.textContent):{},g=j.segments;if(d)d.remove();if(j.store)__sfStore(j.store);var t=document.querySelector('template[data-sf-fill=\"'+n+'\"]'),s=document.querySelector('[data-sf-slot=\"'+n+'\"]');if(t&&s){(window.__sfServer=window.__sfServer||[]).push(t.innerHTML);s.replaceWith(t.content);t.remove();if(g){var c=document.querySelector('script[data-sf-segments]');if(c){try{var j=JSON.parse(c.textContent),q=[j];while(q.length){var x=q.shift();if(x.s===n){x.c=g;break}q.push.apply(q,x.c)}c.textContent=JSON.stringify(j)}catch(e){}}}document.dispatchEvent(new CustomEvent('sf:fill',{detail:n}))}if(j.head)__sfHead(j.head)}function __sfRows(w){var H=document.head,C=H.childNodes,e=null,h=[],o=false,i,n;for(i=0;i<C.length;i++){n=C[i];if(n.nodeType==8){if(n.data=='sf-head')o=true;else if(n.data=='/sf-head'){e=n;break}}else if(o&&n.nodeType==1&&!n.hasAttribute('data-sf-script'))h.push(n)}if(!e)return;var K=function(x){return JSON.stringify([x.localName,Array.from(x.attributes,function(a){return[a.name,a.value]}).sort(),x.textContent])},k=h.map(K);w.forEach(function(r){var x=document.createElement(r.tag);r.attrs.forEach(function(a){x.setAttribute(a[0],a[1])});if(r.children!=null)x.textContent=r.children;var j=k.indexOf(K(x));if(j>=0){k.splice(j,1);h.splice(j,1)}else H.insertBefore(x,e)});h.forEach(function(x){x.remove()})}function __sfHead(h){if(h.head)__sfRows(h.head);if(h.title!=null)document.title=h.title;if(h.description!=null){var m=document.querySelector('meta[name=\"description\"]');if(!m){m=document.createElement('meta');m.name='description';document.head.appendChild(m)}m.content=h.description}(h.scripts||[]).forEach(function(a){var f=window.__sf&&window.__sf.script;if(f){f(a);return}var e=document.createElement('script');for(var k in a)e.setAttribute(k,a[k]);document.head.appendChild(e)})}function __sfStore(o){var g=window;if(g.__sfSeedApply){g.__sfSeedApply(o)}else{(g.__sfSeed=g.__sfSeed||[]).push(o)}}";

/// What the document's capture script runs: it keeps the body as the parser
/// first finished it, before any module or deferred script can change it, so
/// the client can tell the markup the server wrote from what a script set when
/// it later morphs a region. The fill script adds each resolution's template.
pub const CAPTURE_SCRIPT_BODY: &str = "window.__sfServer=[document.body.innerHTML]";

/// The capture script as the document carries it, after the segments sidecar.
pub const CAPTURE_SCRIPT: &str = concat!("<script>", "window.__sfServer=[document.body.innerHTML]", "</script>");

pub const FILL_SCRIPT: &str = concat!("<script>", "function __sfFill(n){var d=document.querySelector('script[data-sf-fill-data=\"'+n+'\"]'),j=d?JSON.parse(d.textContent):{},g=j.segments;if(d)d.remove();if(j.store)__sfStore(j.store);var t=document.querySelector('template[data-sf-fill=\"'+n+'\"]'),s=document.querySelector('[data-sf-slot=\"'+n+'\"]');if(t&&s){(window.__sfServer=window.__sfServer||[]).push(t.innerHTML);s.replaceWith(t.content);t.remove();if(g){var c=document.querySelector('script[data-sf-segments]');if(c){try{var j=JSON.parse(c.textContent),q=[j];while(q.length){var x=q.shift();if(x.s===n){x.c=g;break}q.push.apply(q,x.c)}c.textContent=JSON.stringify(j)}catch(e){}}}document.dispatchEvent(new CustomEvent('sf:fill',{detail:n}))}if(j.head)__sfHead(j.head)}function __sfRows(w){var H=document.head,C=H.childNodes,e=null,h=[],o=false,i,n;for(i=0;i<C.length;i++){n=C[i];if(n.nodeType==8){if(n.data=='sf-head')o=true;else if(n.data=='/sf-head'){e=n;break}}else if(o&&n.nodeType==1&&!n.hasAttribute('data-sf-script'))h.push(n)}if(!e)return;var K=function(x){return JSON.stringify([x.localName,Array.from(x.attributes,function(a){return[a.name,a.value]}).sort(),x.textContent])},k=h.map(K);w.forEach(function(r){var x=document.createElement(r.tag);r.attrs.forEach(function(a){x.setAttribute(a[0],a[1])});if(r.children!=null)x.textContent=r.children;var j=k.indexOf(K(x));if(j>=0){k.splice(j,1);h.splice(j,1)}else H.insertBefore(x,e)});h.forEach(function(x){x.remove()})}function __sfHead(h){if(h.head)__sfRows(h.head);if(h.title!=null)document.title=h.title;if(h.description!=null){var m=document.querySelector('meta[name=\"description\"]');if(!m){m=document.createElement('meta');m.name='description';document.head.appendChild(m)}m.content=h.description}(h.scripts||[]).forEach(function(a){var f=window.__sf&&window.__sf.script;if(f){f(a);return}var e=document.createElement('script');for(var k in a)e.setAttribute(k,a[k]);document.head.appendChild(e)})}function __sfStore(o){var g=window;if(g.__sfSeedApply){g.__sfSeedApply(o)}else{(g.__sfSeed=g.__sfSeed||[]).push(o)}}", "</script>");

/// What React 19 writes as the `action` or `formAction` of a form whose action is a function, `actionJavaScriptURL` in `ReactFizzConfigDOM.js`.
pub const FUNCTION_FORM_ACTION: &str = "javascript:throw new Error('React form unexpectedly submitted.')";

/// React 19's script after a form whose action is a function: it holds a submission made before the island hydrates in `$$reactFormReplay`, which `react-dom/client` replays once it does. Written once per document, as React's server renderer writes it.
pub const FORM_REPLAY_SCRIPT_BODY: &str = "addEventListener(\"submit\",function(a){if(!a.defaultPrevented){var b=a.target,d=a.submitter,c=b.action,e=d;if(d){var f=d.getAttribute(\"formAction\");null!=f&&(c=f,e=null)}\"javascript:throw new Error('React form unexpectedly submitted.')\"===c&&(a.preventDefault(),a=new FormData(b,e),c=b.ownerDocument||b,(c.$$reactFormReplay=c.$$reactFormReplay||[]).push(b,d,a))}});";

/// Whether `html` holds an attribute whose value is [`FUNCTION_FORM_ACTION`].
pub fn writes_function_form_action(html: &str) -> bool {
  html.match_indices(FUNCTION_FORM_ACTION).any(|(at, _)| html[..at].ends_with("=\"") && html[at + FUNCTION_FORM_ACTION.len()..].starts_with('"'))
}

/// Appends the form replay script to `html` when it holds the first function form action of the document `replaying` tracks.
fn with_form_replay(html: &mut String, replaying: &mut bool) {
  if !*replaying && writes_function_form_action(html) {
    *replaying = true;
    html.push_str("<script>");
    html.push_str(FORM_REPLAY_SCRIPT_BODY);
    html.push_str("</script>");
  }
}

/// The executable text that fills slot `n`.
pub fn fill_call(n: u32) -> String {
  format!("__sfFill({n})")
}

/// The `T` row's body and the seed script's: one entry per seeding segment,
/// `k` its key, `p` the slot names from the root to it and `v` what it seeded
/// as a value map, so a reader merges them by position whatever order they
/// arrived in. A promise carries `w`, the keys it will seed, with an empty `v`.
pub fn contributions_to_json(contributions: &[Contribution]) -> Json {
  Json::Array(
    contributions
      .iter()
      .map(|c| {
        let mut row = json!({
          "k": c.segment,
          "p": c.path,
          "v": snapfire_fsr_payload::value_to_json(&snapfire_fsr_core::Value::Map(c.values.clone())),
        });
        if !c.defaults.is_empty() {
          row["d"] = snapfire_fsr_payload::value_to_json(&snapfire_fsr_core::Value::Map(c.defaults.clone()));
        }
        if !c.awaits.is_empty() {
          row["w"] = json!(c.awaits);
        }
        row
      })
      .collect(),
  )
}

/// The seed script a document and a fragment carry, inert for the parser. A fragment's is marked `data-sf-fragment`, so the browser holds it under the region it is swapped into.
fn seed_script(contributions: &[Contribution], fragment: bool) -> String {
  format!(
    "<script type=\"application/json\" data-sf-store{}>{}</script>",
    if fragment { " data-sf-fragment" } else { "" },
    snapfire_fsr_payload::script_json(&contributions_to_json(contributions))
  )
}

/// The `H` row's body: only the fields a segment set, so a reader leaves
/// the rest alone. `scripts` carries the attributes of each script row, which
/// a navigation loads since it writes none as markup. `head` carries every
/// other head row.
pub fn meta_to_json(meta: &Meta) -> Json {
  row_json(meta, &meta.head)
}

/// The `H` row of a response whose document carries `rows`, which a reader
/// makes the document's head rows.
fn row_json(meta: &Meta, rows: &[HeadEl]) -> Json {
  let mut obj = serde_json::Map::new();
  if let Some(title) = &meta.title {
    obj.insert("title".to_owned(), json!(title));
  }
  if let Some(description) = &meta.description {
    obj.insert("description".to_owned(), json!(description));
  }
  let scripts: Vec<Json> = rows.iter().filter(|el| el.is_script()).map(|el| Json::Object(el.attrs.iter().map(|(k, v)| (k.clone(), json!(v))).collect())).collect();
  if !scripts.is_empty() {
    obj.insert("scripts".to_owned(), Json::Array(scripts));
  }
  let head: Vec<Json> = rows
    .iter()
    .filter(|el| !el.is_script())
    .map(|el| {
      let mut row = serde_json::Map::new();
      row.insert("tag".to_owned(), json!(el.tag));
      row.insert("attrs".to_owned(), Json::Array(el.attrs.iter().map(|(k, v)| json!([k, v])).collect()));
      if let Some(children) = &el.children {
        row.insert("children".to_owned(), json!(children));
      }
      Json::Object(row)
    })
    .collect();
  if !head.is_empty() {
    obj.insert("head".to_owned(), Json::Array(head));
  }
  Json::Object(obj)
}

/// The `S` row's body: the resolved node under `n` and, when the subtree has
/// child segments, their sidecar under `g`.
fn fill_to_row_json(node: &Node, segments: &[SegmentInfo]) -> Json {
  let mut obj = serde_json::Map::new();
  obj.insert("n".to_owned(), node_to_row_json(node));
  if !segments.is_empty() {
    obj.insert("g".to_owned(), Json::Array(segments.iter().map(segments_to_json).collect()));
  }
  Json::Object(obj)
}

pub fn segments_to_json(info: &SegmentInfo) -> Json {
  let mut obj = serde_json::Map::new();
  obj.insert("k".to_owned(), json!(info.key));
  if info.digest != 0 {
    obj.insert("d".to_owned(), json!(format!("{:016x}", info.digest)));
  }
  if !info.name.is_empty() {
    obj.insert("n".to_owned(), json!(info.name));
  }
  if let Some(slot) = info.slot {
    obj.insert("s".to_owned(), json!(slot));
  } else {
    obj.insert("p".to_owned(), json!(info.path));
  }
  obj.insert(
    "c".to_owned(),
    Json::Array(info.children.iter().map(segments_to_json).collect()),
  );
  if !info.keep.is_empty() {
    obj.insert("keep".to_owned(), json!(info.keep));
  }
  Json::Object(obj)
}

/// What `segments_to_json` wrote, read back. A `d` that is not sixteen hex
/// digits, a `p` that is not a list of numbers or a missing `k` is an error
/// naming the field.
pub fn segments_from_json(json: &Json) -> Result<SegmentInfo, snapfire_fsr_payload::DecodeError> {
  let err = |m: &str| snapfire_fsr_payload::DecodeError(m.to_owned());
  let obj = json.as_object().ok_or_else(|| err("a segment must be an object"))?;
  let key = obj.get("k").and_then(Json::as_str).ok_or_else(|| err("a segment needs `k`"))?.to_owned();
  let digest = match obj.get("d") {
    None => 0,
    Some(d) => u64::from_str_radix(d.as_str().ok_or_else(|| err("`d` must be a string"))?, 16).map_err(|_| err("`d` must be sixteen hex digits"))?,
  };
  let name = obj.get("n").and_then(Json::as_str).unwrap_or("").to_owned();
  let slot = match obj.get("s") {
    None => None,
    Some(s) => Some(s.as_u64().ok_or_else(|| err("`s` must be a number"))? as u32),
  };
  let mut path = Vec::new();
  if let Some(p) = obj.get("p") {
    for item in p.as_array().ok_or_else(|| err("`p` must be a list"))? {
      path.push(item.as_u64().ok_or_else(|| err("`p` must hold numbers"))? as u32);
    }
  }
  let mut children = Vec::new();
  if let Some(c) = obj.get("c") {
    for item in c.as_array().ok_or_else(|| err("`c` must be a list"))? {
      children.push(segments_from_json(item)?);
    }
  }
  let mut keep = Vec::new();
  if let Some(k) = obj.get("keep") {
    for item in k.as_array().ok_or_else(|| err("`keep` must be a list"))? {
      keep.push(item.as_str().ok_or_else(|| err("`keep` must hold strings"))?.to_owned());
    }
  }
  Ok(SegmentInfo { key, digest, name, path, slot, children, keep })
}

struct PendingSet {
  set: FuturesUnordered<futures_util::future::BoxFuture<'static, crate::assembler::Resolved>>,
}

impl PendingSet {
  fn new(pending: Vec<PendingResolution>) -> Self {
    let set = FuturesUnordered::new();
    for p in pending {
      set.push(p.future);
    }
    Self { set }
  }
}

/// The wire encoding of a streamed response: a `V` row, the `N` tree row, an
/// `H` row when the document has a title or a description, a `T` row when the
/// route seeds the store, an `L` row naming the locale when the request has
/// one, an `E` row naming a module the browser must load for the response's
/// islands when the head names one, a `D` row carrying the locale's message
/// catalog as a JSON object when the head holds one, a `C` row naming the
/// stylesheets this response needs beyond the document's own, then the `G` segment
/// sidecar row, which closes the eager wave: a navigator applies the tree the
/// moment it reads `G`. Then one `S` row per resolution in completion order,
/// each followed by an `H` row when the resolved segment described the
/// document and a `T` row when it seeded the store. A resolution may
/// introduce new slots, which join the set.
pub fn wire_stream(assembly: Assembly) -> impl Stream<Item = String> + Send {
  let mut header = format!(
    "V {}\nN {}\n",
    match &assembly.version {
      Some(version) => json!({ "fmt": FORMAT_VERSION, "enc": "json", "ver": version }),
      None => json!({ "fmt": FORMAT_VERSION, "enc": "json" }),
    },
    node_to_row_json(&assembly.tree)
  );
  if let Some(theme) = &assembly.theme {
    let mut head = row_json(&assembly.meta, &assembly.rows);
    if let Json::Object(fields) = &mut head {
      fields.insert("theme".to_owned(), json!(theme.name));
      fields.insert("scheme".to_owned(), json!(theme.scheme));
      fields.insert("forced".to_owned(), json!(theme.forced));
    }
    header.push_str(&format!("H {head}\n"));
  } else if !assembly.meta.is_empty() || !assembly.rows.is_empty() {
    header.push_str(&format!("H {}\n", row_json(&assembly.meta, &assembly.rows)));
  }
  if !assembly.contributions.is_empty() {
    header.push_str(&format!("T {}\n", contributions_to_json(&assembly.contributions)));
  }
  if !assembly.locale.tag.is_empty() {
    header.push_str(&format!("L {}\n", json!(assembly.locale.tag)));
  }
  if let Some(entry) = &assembly.entry {
    header.push_str(&format!("E {}\n", json!(entry)));
  }
  if !assembly.styles.is_empty() {
    header.push_str(&format!("C {}\n", json!(assembly.styles)));
  }
  if let Some(catalog) = &assembly.catalog {
    header.push_str(&format!("D {catalog}\n"));
  }
  if let Some(notice) = &assembly.notice {
    header.push_str(&format!("A {}\n", json!({ "notice": snapfire_fsr_payload::value_to_json(notice) })));
  }
  header.push_str(&format!("G {}\n", segments_to_json(&assembly.segments)));
  let pending = PendingSet::new(assembly.pending);

  stream::once(async move { header }).chain(stream::unfold(pending, |mut state| async move {
    let resolved = state.set.next().await?;
    tracing::debug!(target: "fsr::stream", slot = resolved.slot.0, "slot resolved");
    for p in resolved.pending {
      state.set.push(p.future);
    }
    let mut row = String::new();
    if !resolved.contributions.is_empty() {
      row.push_str(&format!("T {}\n", contributions_to_json(&resolved.contributions)));
    }
    row.push_str(&format!("S {} {}\n", resolved.slot.0, fill_to_row_json(&resolved.node, &resolved.segments)));
    if !resolved.meta.is_empty() {
      row.push_str(&format!("H {}\n", row_json(&resolved.meta, &resolved.rows)));
    }
    Some((row, state))
  }))
}

/// Serializes a segment's subtree wrapped in its comment delimiters, recursing
/// into child segments at their sidecar positions. Slot-addressed (deferred)
/// children are skipped: their DOM region is the `data-sf-slot` element.
fn write_segment(session: &mut HtmlSession, node: &Node, info: &SegmentInfo, out: &mut String) {
  out.push_str(&format!("<!--sf-g:{}-->", escape_key(&info.key)));
  let outer = session.enter_segment(&info.key);

  if let Some(inner) = info.children.iter().find(|c| c.slot.is_none() && c.path.is_empty()) {
    write_segment(session, node, inner, out);
  } else {
    let positioned: Vec<(&[u32], &SegmentInfo)> = info
      .children
      .iter()
      .filter(|c| c.slot.is_none() && !c.path.is_empty())
      .map(|c| (c.path.as_slice(), c))
      .collect();
    write_positioned(session, node, &positioned, out);
  }

  session.enter_segment(&outer);
  out.push_str("<!--/sf-g-->");
}

/// Writes `node` with each positioned child segment wrapped at its path,
/// descending through `Seq` items and an island's children alike.
fn write_positioned(session: &mut HtmlSession, node: &Node, positioned: &[(&[u32], &SegmentInfo)], out: &mut String) {
  if positioned.is_empty() {
    session.write_into(node, out);
    return;
  }
  let write_items = |session: &mut HtmlSession, items: &[Node], out: &mut String| {
    for (idx, item) in items.iter().enumerate() {
      let here: Vec<(&[u32], &SegmentInfo)> = positioned
        .iter()
        .filter(|(p, _)| p[0] == idx as u32)
        .map(|(p, c)| (&p[1..], *c))
        .collect();
      match here.iter().find(|(p, _)| p.is_empty()) {
        Some((_, child)) => write_segment(session, item, child, out),
        None => write_positioned(session, item, &here, out),
      }
    }
  };
  match node {
    Node::Seq(items) => write_items(session, items, out),
    Node::Client { module, props, children, rendered } => {
      let open = session.open_client(module, props, *rendered, out);
      write_items(session, children, out);
      session.close_client(open, props, out);
    }
    _ => session.write_into(node, out),
  }
}

/// The first-response encoding of a streamed page: the tree with segment
/// delimiters, its placed content, the sidecar as an inert script for the
/// navigator, fallbacks in place and the fill script, then per resolution its
/// placed content and one inert template plus fill call. Island ids stay
/// unique across the whole response because one `HtmlSession` spans it.
pub fn html_stream(assembly: Assembly) -> impl Stream<Item = String> + Send {
  let mut session = HtmlSession::new();
  let mut first = String::new();
  write_segment(&mut session, &assembly.tree, &assembly.segments, &mut first);
  session.finish(&mut first);
  first.push_str(&session.take_placed());
  first.push_str(&format!(
    "<script type=\"application/json\" data-sf-segments>{}</script>",
    snapfire_fsr_payload::script_json(&segments_to_json(&assembly.segments))
  ));
  if !assembly.contributions.is_empty() {
    first.push_str(&seed_script(&assembly.contributions, false));
  }
  first.push_str(CAPTURE_SCRIPT);
  if !assembly.pending.is_empty() {
    first.push_str(FILL_SCRIPT);
  }
  let mut replaying = false;
  with_form_replay(&mut first, &mut replaying);
  let state = HtmlState {
    pending: PendingSet::new(assembly.pending),
    session,
    replaying,
  };

  stream::once(async move { first }).chain(stream::unfold(state, |mut state| async move {
    let resolved = state.pending.set.next().await?;
    for p in resolved.pending {
      state.pending.set.push(p.future);
    }
    let slot = resolved.slot.0;
    let info = SegmentInfo {
      key: resolved.key,
      digest: 0,
      name: String::new(),
      path: Vec::new(),
      slot: None,
      children: resolved.segments,
      keep: Vec::new(),
    };
    let mut body = String::new();
    write_segment(&mut state.session, &resolved.node, &info, &mut body);
    state.session.finish(&mut body);
    let mut data = serde_json::Map::new();
    if !resolved.contributions.is_empty() {
      data.insert("store".to_owned(), contributions_to_json(&resolved.contributions));
    }
    if !info.children.is_empty() {
      data.insert("segments".to_owned(), Json::Array(info.children.iter().map(segments_to_json).collect()));
    }
    if !resolved.meta.is_empty() {
      data.insert("head".to_owned(), row_json(&resolved.meta, &resolved.rows));
    }
    let mut chunk = state.session.take_placed();
    chunk.push_str(&format!("<template data-sf-fill=\"{slot}\">{body}</template>"));
    if !data.is_empty() {
      chunk.push_str(&format!("<script type=\"application/json\" data-sf-fill-data=\"{slot}\">{}</script>", snapfire_fsr_payload::script_json(&Json::Object(data))));
    }
    chunk.push_str(&format!("<script>{}</script>", fill_call(slot)));
    with_form_replay(&mut chunk, &mut state.replaying);
    Some((chunk, state))
  }))
}

struct HtmlState {
  pending: PendingSet,
  session: HtmlSession,
  /// Whether the document has carried the form replay script.
  replaying: bool,
}

/// The slot a layout's `children` fill, which is the chain from the shell down to the page.
const CONTENT: &str = "content";

/// One segment of a route as markup with nothing around it: the page when
/// `slot` is `None`, otherwise the parallel slot it names, wherever that slot
/// sits on the route. Every deferred segment inside it is resolved first, so
/// nothing streams and no fallback is written; there are no segment
/// delimiters and no sidecar. The store the route seeded follows the markup as
/// the same inert script a document carries, so whatever swaps the fragment in
/// can adopt it. `None` when the route has no slot by that name.
pub async fn fragment_html(assembly: Assembly, slot: Option<&str>) -> Option<String> {
  let Assembly { tree, pending, segments, mut contributions, .. } = assembly;
  let mut fills: HashMap<u32, Node> = HashMap::new();
  let mut set = PendingSet::new(pending);
  while let Some(resolved) = set.set.next().await {
    for p in resolved.pending {
      set.set.push(p.future);
    }
    contributions.extend(resolved.contributions);
    fills.insert(resolved.slot.0, resolved.node);
  }
  let target = match slot {
    None => page_node(&tree, &segments, &fills)?,
    Some(name) => slot_node(&tree, &segments, &fills, name)?,
  };
  let mut target = target.clone();
  fill(&mut target, &mut fills);
  let mut session = HtmlSession::new();
  let mut out = session.serialize(&target);
  out.push_str(&session.take_placed());
  if !contributions.is_empty() {
    out.push_str(&seed_script(&contributions, true));
  }
  Some(out)
}

/// Where a child segment's subtree is: at its sidecar path inside the parent's
/// node or among the fills when it was deferred.
fn segment_node<'a>(parent: &'a Node, info: &SegmentInfo, fills: &'a HashMap<u32, Node>) -> Option<&'a Node> {
  match info.slot {
    Some(id) => fills.get(&id),
    None => node_at(parent, &info.path),
  }
}

/// The same addressing `write_positioned` walks: an index steps into a `Seq`
/// item or an island's child.
fn node_at<'a>(node: &'a Node, path: &[u32]) -> Option<&'a Node> {
  let Some((&first, rest)) = path.split_first() else { return Some(node) };
  let items = match node {
    Node::Seq(items) => items,
    Node::Client { children, .. } => children,
    _ => return None,
  };
  node_at(items.get(first as usize)?, rest)
}

/// The innermost segment reached through `content` slots.
fn page_node<'a>(node: &'a Node, info: &SegmentInfo, fills: &'a HashMap<u32, Node>) -> Option<&'a Node> {
  match info.children.iter().find(|c| c.name == CONTENT) {
    Some(child) => page_node(segment_node(node, child, fills)?, child, fills),
    None => Some(node),
  }
}

/// The first segment named `name`, depth first in sidecar order.
fn slot_node<'a>(node: &'a Node, info: &SegmentInfo, fills: &'a HashMap<u32, Node>, name: &str) -> Option<&'a Node> {
  for child in &info.children {
    let Some(child_node) = segment_node(node, child, fills) else { continue };
    if child.name == name {
      return Some(child_node);
    }
    if let Some(found) = slot_node(child_node, child, fills, name) {
      return Some(found);
    }
  }
  None
}

/// Replaces every `Pending` under `node` with what resolved for its slot, recursing into what it put there.
fn fill(node: &mut Node, fills: &mut HashMap<u32, Node>) {
  match node {
    Node::Pending { slot, .. } => {
      if let Some(resolved) = fills.remove(&slot.0) {
        *node = resolved;
        fill(node, fills);
      }
    }
    Node::Seq(items) => items.iter_mut().for_each(|item| fill(item, fills)),
    Node::Client { children, .. } => children.iter_mut().for_each(|child| fill(child, fills)),
    Node::Placed { nodes, .. } => nodes.iter_mut().for_each(|node| fill(node, fills)),
    Node::Text(_) | Node::Raw(_) | Node::Slot(_) | Node::Outlet(_) => {}
  }
}
