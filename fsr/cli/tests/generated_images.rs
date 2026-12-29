//! An `opengraph-image.tsx` or `twitter-image.tsx` beside a page: lowered to a
//! component, drawn at its own URL with the page loader's data and named in
//! the page's head.

use std::path::PathBuf;

use bytes::Bytes;
use snapfire_fsr_cli::new::{create, NewOptions};
use snapfire_fsr_cli::{build, write, Options};
use snapfire_fsr_host::config::Config;
use snapfire_fsr_host::{Host, RenderMode};
use snapfire_fsr_runtime::SessionCell;

static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const PAGE: &str = "export default function Page({ notice }: { notice: { title: string } }) {\n  return <main>{notice.title}</main>;\n}\n";

const LOADER: &str = r#"import { fail } from "@snapfire/fsr/host";
import type { Ctx } from "@snapfire/fsr/host";

const notices = [{ id: "roof", title: "Roof work on the east stair" }];

export async function load({ params }: Ctx<"/notice/{id}">) {
  const found = notices.filter((n) => n.id === params.id);
  if (found.length === 0) fail("not_found", `no notice ${params.id}`);
  return { notice: found[0] };
}
"#;

const IMAGE: &str = r##"export const size = { width: 600, height: 315 };
export const alt = "A notice";

export default function Image({ notice, params }: { notice: { title: string }; params: { id: string } }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", width: "100%", height: "100%", padding: 32, backgroundColor: "#1e3a8a", color: "white" }}>
      <span style={{ fontSize: 20 }}>Notice {params.id}</span>
      <h1 style={{ fontSize: 48, margin: 0 }}>{notice.title}</h1>
    </div>
  );
}
"##;

fn project(tag: &str, files: &[(&str, &str)]) -> PathBuf {
  let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  let root = snapfire_fsr_test_internal::scratch_root().join(format!("fsr-cli-generated-{}-{n}-{tag}", std::process::id()));
  let _ = std::fs::remove_dir_all(&root);
  create(&root, NewOptions::default().fetch(false)).unwrap();
  let app = root.join("app");
  for (path, text) in files {
    let file = app.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
  }
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[document]\n", "[document]\norigin = \"https://board.example\"\n", 1);
  std::fs::write(&config, text).unwrap();
  root
}

fn get(host: &Host, path: &str) -> (u16, String, Vec<u8>) {
  let req = http::Request::get(path).header("accept", "image/avif,image/webp,*/*").body(Bytes::new()).unwrap();
  tokio::runtime::Runtime::new().unwrap().block_on(async {
    use http_body_util::BodyExt as _;
    let response = host.handle(req).await;
    let status = response.status().as_u16();
    let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    let bytes = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, kind, bytes)
  })
}

/// The width and height a PNG's header carries.
fn png_size(bytes: &[u8]) -> (u32, u32) {
  assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
  (u32::from_be_bytes(bytes[16..20].try_into().unwrap()), u32::from_be_bytes(bytes[20..24].try_into().unwrap()))
}

#[test]
fn a_generated_image_is_drawn_from_the_page_data_at_its_own_url_and_named_in_the_head() {
  let root = project("drawn", &[("routes/notice/[id]/page.tsx", PAGE), ("routes/notice/[id]/page.loader.ts", LOADER), ("routes/notice/[id]/opengraph-image.tsx", IMAGE)]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  let host = Host::from_config(Config::load(&root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"));

  let page = tokio::runtime::Runtime::new().unwrap().block_on(host.render_to_string("/notice/roof", RenderMode::Html, SessionCell::default())).unwrap();
  assert!(page.contains("<meta property=\"og:image\" content=\"https://board.example/notice/roof/opengraph-image.png?v="), "the page names its own image, absolute: {page}");
  assert!(page.contains("<meta property=\"og:image:width\" content=\"600\">") && page.contains("<meta property=\"og:image:height\" content=\"315\">"), "{page}");
  assert!(page.contains("<meta property=\"og:image:type\" content=\"image/png\">") && page.contains("<meta property=\"og:image:alt\" content=\"A notice\">"), "{page}");

  let (status, kind, bytes) = get(&host, "/notice/roof/opengraph-image.png");
  assert_eq!((status, kind.as_str()), (200, "image/png"), "{}", String::from_utf8_lossy(&bytes));
  assert_eq!(png_size(&bytes), (600, 315));

  let (status, _, _) = get(&host, "/notice/nowhere/opengraph-image.png");
  assert_eq!(status, 404, "the loader's not found answers the image too");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_generated_image_the_build_cannot_draw_is_refused() {
  let stateful = "import { useState } from \"react\";\nexport default function Image() {\n  const [n] = useState(0);\n  return <div onClick={() => {}}>{n}</div>;\n}\n";
  let webp = "export const contentType = \"image/webp\";\nexport default function Image() {\n  return <div>x</div>;\n}\n";
  let computed = "const w = 1200;\nexport const size = { width: w, height: 630 };\nexport default function Image() {\n  return <div>x</div>;\n}\n";
  let plain = "export default function Image() {\n  return <div>x</div>;\n}\n";
  for (tag, files, says) in [
    ("state", vec![("routes/page.tsx", PAGE), ("routes/opengraph-image.tsx", stateful)], "state or a handler"),
    ("webp", vec![("routes/page.tsx", PAGE), ("routes/opengraph-image.tsx", webp)], "image/png` or `image/jpeg"),
    ("computed", vec![("routes/page.tsx", PAGE), ("routes/opengraph-image.tsx", computed)], "literal numbers"),
    ("orphan", vec![("routes/page.tsx", PAGE), ("routes/deep/opengraph-image.tsx", plain)], "there is none"),
  ] {
    let root = project(tag, &files);
    let app = root.join("app");
    let error = build(&app, &Options::beside(&app)).err().unwrap_or_else(|| panic!("{tag}: refused")).to_string();
    assert!(error.contains(says), "{tag}: {error}");
    std::fs::remove_dir_all(&root).unwrap();
  }
}

fn boot(root: &std::path::Path) -> Host {
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  write(&app, &built).unwrap();
  Host::from_config(Config::load(root).unwrap()).unwrap().build().unwrap_or_else(|e| panic!("boots: {e}"))
}

fn page_html(host: &Host, path: &str) -> String {
  tokio::runtime::Runtime::new().unwrap().block_on(host.render_to_string(path, RenderMode::Html, SessionCell::default())).unwrap()
}

const LAYOUT: &str = "export default function Layout({ children }: { children: unknown }) {\n  return <section>{children}</section>;\n}\n";

#[test]
fn an_image_beside_a_layout_covers_the_pages_under_it_with_the_layouts_data_and_a_nearer_one_replaces_it() {
  let board = "export default function Image({ board, params }: { board: string; params: { id?: string } }) {\n  return <div style={{ display: \"flex\", width: \"100%\", height: \"100%\", backgroundColor: \"#000\", color: \"#fff\" }}>{board} {params.id}</div>;\n}\n";
  let root = project("layout", &[
    ("routes/notice/layout.tsx", LAYOUT),
    ("routes/notice/layout.loader.ts", "export async function load() {\n  return { board: \"Main board\" };\n}\n"),
    ("routes/notice/opengraph-image.tsx", board),
    ("routes/notice/[id]/page.tsx", PAGE),
    ("routes/notice/[id]/page.loader.ts", LOADER),
    ("routes/notice/archive/page.tsx", "export default function Page() {\n  return <main>archive</main>;\n}\n"),
    ("routes/notice/archive/opengraph-image.tsx", "export const size = { width: 400, height: 200 };\nexport default function Image() {\n  return <div>archive</div>;\n}\n"),
  ]);
  let host = boot(&root);
  let page = page_html(&host, "/notice/roof");
  assert!(page.contains("<meta property=\"og:image\" content=\"https://board.example/notice/roof/opengraph-image.png?v="), "{page}");
  let (status, _, bytes) = get(&host, "/notice/roof/opengraph-image.png");
  assert_eq!(status, 200, "{}", String::from_utf8_lossy(&bytes));
  assert_eq!(png_size(&bytes), (1200, 630), "the layout's image at its default size");
  let archive = page_html(&host, "/notice/archive");
  assert!(archive.contains("/notice/archive/opengraph-image.png?v=") && archive.contains("<meta property=\"og:image:width\" content=\"400\">"), "the nearer image replaces the layout's: {archive}");
  let (_, _, bytes) = get(&host, "/notice/archive/opengraph-image.png");
  assert_eq!(png_size(&bytes), (400, 200));
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_image_with_its_own_loader_draws_from_that_loaders_data() {
  let root = project("loader", &[
    ("routes/about/page.tsx", "export default function Page() {\n  return <main>about</main>;\n}\n"),
    ("routes/about/opengraph-image.tsx", "export default function Image({ headline }: { headline: string }) {\n  return <div>{headline}</div>;\n}\n"),
    ("routes/about/opengraph-image.loader.ts", "import { fail } from \"@snapfire/fsr/host\";\nexport async function load() {\n  fail(\"not_found\", \"the card has no headline yet\");\n  return { headline: \"\" };\n}\n"),
  ]);
  let host = boot(&root);
  let (status, _, body) = get(&host, "/about/opengraph-image.png");
  assert_eq!(status, 404, "the image's own loader ran, not the page's absent one");
  assert!(String::from_utf8_lossy(&body).contains("the card has no headline yet"));
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_image_beside_a_page_covers_the_pages_under_it_with_that_pages_data() {
  let root = project("beside", &[
    ("routes/notice/[id]/page.tsx", PAGE),
    ("routes/notice/[id]/page.loader.ts", LOADER),
    ("routes/notice/[id]/opengraph-image.tsx", IMAGE),
    ("routes/notice/[id]/history/page.tsx", "export default function Page({ entries }: { entries: number }) {\n  return <main>{entries}</main>;\n}\n"),
    ("routes/notice/[id]/history/page.loader.ts", "export async function load() {\n  return { entries: 3 };\n}\n"),
  ]);
  let host = boot(&root);
  let page = page_html(&host, "/notice/roof/history");
  assert!(page.contains("<meta property=\"og:image\" content=\"https://board.example/notice/roof/history/opengraph-image.png?v="), "{page}");
  let (status, kind, bytes) = get(&host, "/notice/roof/history/opengraph-image.png");
  assert_eq!((status, kind.as_str()), (200, "image/png"), "{}", String::from_utf8_lossy(&bytes));
  assert_eq!(png_size(&bytes), (600, 315));
  let (status, _, body) = get(&host, "/notice/nowhere/history/opengraph-image.png");
  assert_eq!(status, 404, "the notice page's loader ran for the history page's params: {}", String::from_utf8_lossy(&body));
  assert!(String::from_utf8_lossy(&body).contains("no notice nowhere"));
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_module_listing_its_images_names_each_in_the_head_and_draws_each_at_its_id() {
  let listed = "export function images({ params }: { params: { id: string } }) {\n  return [{ id: \"small\", size: { width: 300, height: 150 }, alt: `Small ${params.id}` }, { id: \"wide\" }];\n}\n\nexport default function Image({ id }: { id: string }) {\n  return <div style={{ display: \"flex\", width: \"100%\", height: \"100%\" }}>{id}</div>;\n}\n";
  let root = project("listed", &[("routes/notice/[id]/page.tsx", PAGE), ("routes/notice/[id]/page.loader.ts", LOADER), ("routes/notice/[id]/opengraph-image.tsx", listed)]);
  let host = boot(&root);
  let page = page_html(&host, "/notice/roof");
  assert!(page.contains("<meta property=\"og:image\" content=\"https://board.example/notice/roof/opengraph-image/small?v="), "{page}");
  assert!(page.contains("<meta property=\"og:image\" content=\"https://board.example/notice/roof/opengraph-image/wide?v="), "every listed image keeps its row: {page}");
  assert!(page.contains("<meta property=\"og:image:width\" content=\"300\">") && page.contains("<meta property=\"og:image:width\" content=\"1200\">") && page.contains("<meta property=\"og:image:alt\" content=\"Small roof\">"), "{page}");
  let (status, kind, bytes) = get(&host, "/notice/roof/opengraph-image/small");
  assert_eq!((status, kind.as_str()), (200, "image/png"), "{}", String::from_utf8_lossy(&bytes));
  assert_eq!(png_size(&bytes), (300, 150));
  let (_, _, bytes) = get(&host, "/notice/roof/opengraph-image/wide");
  assert_eq!(png_size(&bytes), (1200, 630));
  let (status, _, _) = get(&host, "/notice/roof/opengraph-image/nope");
  assert_eq!(status, 404, "an id the list does not name");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_prerender_writes_each_pages_images_and_production_serves_them() {
  let paths = format!("{LOADER}\nexport const paths = () => [{{ id: \"roof\" }}];\n");
  let root = project("prerender", &[("routes/notice/[id]/page.tsx", PAGE), ("routes/notice/[id]/page.loader.ts", &paths), ("routes/notice/[id]/opengraph-image.tsx", IMAGE)]);
  let config = root.join("config/fsr.common.toml");
  let text = std::fs::read_to_string(&config).unwrap().replacen("[server]\n", "[server]\nprerender = \"dist/prerender\"\n", 1);
  std::fs::write(&config, text).unwrap();
  let host = boot(&root);
  let dir = root.join("app/dist/prerender");
  let written = tokio::runtime::Runtime::new().unwrap().block_on(host.prerender(&dir)).unwrap();
  let image = dir.join("notice/roof/opengraph-image.png");
  assert!(written.iter().any(|(served, file)| served == "/notice/roof/opengraph-image.png" && *file == image), "{written:?}");
  assert_eq!(png_size(&std::fs::read(&image).unwrap()), (600, 315));

  std::fs::write(&image, solid_png()).unwrap();
  let mut production = Config::load(&root).unwrap();
  production.server.dev = Some(false);
  production.session.key = Some(snapfire_fsr_host::config::Secret::new("a-test-key-of-sixty-four-characters-for-the-production-boot-0123"));
  let host = Host::from_config(production).unwrap().build().unwrap();
  let (status, kind, bytes) = get(&host, "/notice/roof/opengraph-image.png");
  assert_eq!((status, kind.as_str()), (200, "image/png"));
  assert_eq!(png_size(&bytes), (2, 1), "production answers from the prerendered file");
  std::fs::remove_dir_all(&root).unwrap();
}

/// A 2 by 1 PNG.
fn solid_png() -> Vec<u8> {
  vec![137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 14, 73, 68, 65, 84, 120, 156, 99, 96, 96, 96, 0, 0, 0, 6, 0, 1, 5, 103, 225, 201, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130]
}

#[test]
fn a_font_entry_names_the_scripts_its_faces_draw_and_an_unknown_one_refuses_the_boot() {
  let woff2 = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/Fraunces-vietnamese.woff2")).unwrap();
  for (scripts, boots) in [("[\"Latin\"]", true), ("[\"Klingon\"]", false)] {
    let root = project("scripts", &[("routes/page.tsx", PAGE), ("routes/opengraph-image.tsx", "export default function Image() {\n  return <div>Ơ</div>;\n}\n")]);
    std::fs::create_dir_all(root.join("app/fonts")).unwrap();
    std::fs::write(root.join("app/fonts/Fraunces-vietnamese.woff2"), &woff2).unwrap();
    let config = root.join("config/fsr.common.toml");
    let text = std::fs::read_to_string(&config).unwrap() + &format!("\n[fonts.serif]\nfamily = \"Fraunces\"\nscripts = {scripts}\n");
    std::fs::write(&config, text).unwrap();
    let app = root.join("app");
    let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
    write(&app, &built).unwrap();
    let booted = Host::from_config(Config::load(&root).unwrap()).unwrap().build();
    match (booted, boots) {
      (Ok(_), true) => {}
      (Err(e), false) => assert!(e.to_string().contains("fonts.serif.scripts") && e.to_string().contains("Klingon"), "{e}"),
      (Ok(_), false) => panic!("an unknown script booted"),
      (Err(e), true) => panic!("refused: {e}"),
    }
    std::fs::remove_dir_all(&root).unwrap();
  }
}

#[test]
fn an_image_with_its_own_loader_gets_a_generated_props_type() {
  let root = project("typed", &[
    ("routes/page.tsx", "export default function Page() {\n  return <main>home</main>;\n}\n"),
    ("routes/opengraph-image.tsx", "import type { RootOpengraphImageProps } from \"@generated/client\";\nexport default function Image({ count }: RootOpengraphImageProps) {\n  return <div>{count}</div>;\n}\n"),
    ("routes/opengraph-image.loader.ts", "export async function load() {\n  return { count: 3, latest: \"A post\" };\n}\n"),
    ("routes/notice/[id]/page.tsx", PAGE),
    ("routes/notice/[id]/page.loader.ts", LOADER),
    ("routes/notice/[id]/twitter-image.tsx", "export default function Image({ title }: { title: string }) {\n  return <div>{title}</div>;\n}\n"),
    ("routes/notice/[id]/twitter-image.loader.ts", "export async function load() {\n  return { title: \"Notice\" };\n}\n"),
    ("routes/notice/[id]/opengraph-image.tsx", IMAGE),
  ]);
  let app = root.join("app");
  let built = build(&app, &Options::beside(&app)).unwrap_or_else(|e| panic!("builds: {e}"));
  let client = &built.files.iter().find(|(name, _)| name == "generated/client.ts").unwrap().1;
  assert!(client.contains("export type RootOpengraphImageProps = Loaded<typeof import(\"../routes/opengraph-image.loader\"), \"load\">;"), "{client}");
  assert!(client.contains("export type NoticeIdTwitterImageProps = Loaded<typeof import(\"../routes/notice/[id]/twitter-image.loader\"), \"load\">;"), "{client}");
  assert_eq!(client.matches("export type NoticeIdProps =").count(), 1, "an image drawing from its page's data adds no second page type: {client}");
  std::fs::remove_dir_all(&root).unwrap();
}

const DOC_PAGE: &str = "export default function Page({ doc }: { doc: { title: string } }) {\n  return <main>{doc.title}</main>;\n}\n";

const DOC_LOADER: &str = r#"import { fail } from "@snapfire/fsr/host";
import type { Ctx } from "@snapfire/fsr/host";

export async function load({ params }: Ctx<"/docs/{*rest}">) {
  if (params.rest === "missing") fail("not_found", "no such doc");
  return { doc: { title: `Doc ${params.rest}` } };
}
"#;

const DOC_IMAGE: &str = r##"export const size = { width: 600, height: 315 };

export default function Image({ doc }: { doc: { title: string } }) {
  return <div style={{ display: "flex", width: "100%", height: "100%", backgroundColor: "#1e3a8a", color: "white" }}>{doc.title}</div>;
}
"##;

#[test]
fn an_image_beside_a_catch_all_page_is_drawn_at_the_pages_own_url() {
  let root = project("catch-all", &[("routes/docs/[...rest]/page.tsx", DOC_PAGE), ("routes/docs/[...rest]/page.loader.ts", DOC_LOADER), ("routes/docs/[...rest]/opengraph-image.tsx", DOC_IMAGE)]);
  let host = boot(&root);
  let page = page_html(&host, "/docs/guide/intro");
  assert!(page.contains("<main>Doc guide/intro</main>"), "the page still answers its own URL: {page}");
  assert!(page.contains("<meta property=\"og:image\" content=\"https://board.example/docs/guide/intro/opengraph-image.png?v="), "{page}");
  let (status, kind, bytes) = get(&host, "/docs/guide/intro/opengraph-image.png");
  assert_eq!((status, kind.as_str()), (200, "image/png"), "{}", String::from_utf8_lossy(&bytes));
  assert_eq!(png_size(&bytes), (600, 315));
  let (status, _, _) = get(&host, "/docs/missing/opengraph-image.png");
  assert_eq!(status, 404, "the loader's not found answers the image too");
  std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_catch_all_page_listing_its_images_draws_each_at_its_id() {
  let listed = "export function images() {\n  return [{ id: \"small\", size: { width: 300, height: 150 } }];\n}\n\nexport default function Image({ id }: { id: string }) {\n  return <div style={{ display: \"flex\", width: \"100%\", height: \"100%\" }}>{id}</div>;\n}\n";
  let root = project("catch-all-listed", &[("routes/docs/[...rest]/page.tsx", DOC_PAGE), ("routes/docs/[...rest]/page.loader.ts", DOC_LOADER), ("routes/docs/[...rest]/opengraph-image.tsx", listed)]);
  let host = boot(&root);
  let page = page_html(&host, "/docs/guide/intro");
  assert!(page.contains("<meta property=\"og:image\" content=\"https://board.example/docs/guide/intro/opengraph-image/small?v="), "{page}");
  let (status, kind, bytes) = get(&host, "/docs/guide/intro/opengraph-image/small");
  assert_eq!((status, kind.as_str()), (200, "image/png"), "{}", String::from_utf8_lossy(&bytes));
  assert_eq!(png_size(&bytes), (300, 150));
  let (status, _, _) = get(&host, "/docs/guide/intro/opengraph-image/nope");
  assert_eq!(status, 404, "an id the list does not name");
  std::fs::remove_dir_all(&root).unwrap();
}

/// `portrait_png()` as base64.
const PORTRAIT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEElEQVR42mM4IScHRAwQCgAfJgQRSo6NIAAAAABJRU5ErkJggg==";

/// A red PNG two pixels square.
fn portrait_png() -> Vec<u8> {
  vec![137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0, 253, 212, 154, 115, 0, 0, 0, 16, 73, 68, 65, 84, 120, 218, 99, 56, 33, 39, 7, 68, 12, 16, 10, 0, 31, 38, 4, 17, 74, 142, 141, 32, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130]
}

/// A card on white with whatever `inside` draws, its props typed as `props`.
fn portrait_card(props: &str, inside: &str) -> String {
  format!("export const size = {{ width: 200, height: 100 }};\n\nexport default function Image({props}) {{\n  return (\n    <div style={{{{ display: \"flex\", width: \"100%\", height: \"100%\", backgroundColor: \"#fff\" }}}}>\n      {inside}\n    </div>\n  );\n}}\n")
}

const ABOUT_PAGE: &str = "export default function Page() {\n  return <main>about</main>;\n}\n";

/// The card at `/about/opengraph-image.png` of a project with these files beside the about page.
fn about_card(tag: &str, files: &[(&str, &str)], prepare: impl Fn(&std::path::Path)) -> Vec<u8> {
  let mut all = vec![("routes/about/page.tsx", ABOUT_PAGE)];
  all.extend_from_slice(files);
  let root = project(tag, &all);
  prepare(&root);
  let host = boot(&root);
  let (status, kind, bytes) = get(&host, "/about/opengraph-image.png");
  assert_eq!((status, kind.as_str()), (200, "image/png"), "{tag}: {}", String::from_utf8_lossy(&bytes));
  std::fs::remove_dir_all(&root).unwrap();
  bytes
}

fn inlined_portrait_card() -> Vec<u8> {
  let inline = portrait_card("{}: {}", &format!("<img src=\"data:image/png;base64,{PORTRAIT}\" width={{80}} height={{40}} />"));
  about_card("portrait-inline", &[("routes/about/opengraph-image.tsx", &inline)], |_| {})
}

fn empty_portrait_card() -> Vec<u8> {
  about_card("portrait-none", &[("routes/about/opengraph-image.tsx", &portrait_card("{}: {}", "<span></span>"))], |_| {})
}

#[test]
fn a_card_draws_an_image_from_the_bytes_its_loader_hands_it() {
  let loader = format!("export async function load() {{\n  return {{ portrait: Uint8Array.fromBase64(\"{PORTRAIT}\") }};\n}}\n");
  let image = portrait_card("{ portrait }: { portrait: Uint8Array }", "<img src={`data:image/png;base64,${portrait.toBase64()}`} width={80} height={40} />");
  let handed = about_card("portrait-bytes", &[("routes/about/opengraph-image.tsx", &image), ("routes/about/opengraph-image.loader.ts", &loader)], |_| {});
  assert!(handed == inlined_portrait_card(), "the loader's bytes draw what the same image written into the card draws");
  assert!(handed != empty_portrait_card(), "the image is on the card");
}

#[test]
fn a_card_draws_an_image_one_of_the_apps_static_roots_serves() {
  let loader = "export async function load() {\n  return { portrait: \"/content/portraits/ada.png\" };\n}\n";
  let image = portrait_card("{ portrait }: { portrait: string }", "<img src={portrait} width={80} height={40} />");
  let served = about_card("portrait-static", &[("routes/about/opengraph-image.tsx", &image), ("routes/about/opengraph-image.loader.ts", loader)], |root| {
    let dir = root.join("content/portraits");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ada.png"), portrait_png()).unwrap();
    let config = root.join("config/fsr.common.toml");
    let text = format!("{}\n[[static]]\nroute = \"/content\"\ndir = \"{}\"\n", std::fs::read_to_string(&config).unwrap(), root.join("content").display());
    std::fs::write(&config, text).unwrap();
  });
  assert!(served == inlined_portrait_card(), "the static root's file draws what the same image written into the card draws");
  assert!(served != empty_portrait_card(), "the image is on the card");
}

/// A blue PNG three pixels by two, as long as `portrait_png()`.
/// The pixels of `portrait_png` as a lossless WebP.
fn portrait_webp() -> Vec<u8> {
  vec![82, 73, 70, 70, 110, 0, 0, 0, 87, 69, 66, 80, 86, 80, 56, 76, 97, 0, 0, 0, 47, 1, 64, 0, 16, 205, 85, 32, 34, 2, 30, 136, 4, 0, 0, 0, 0, 128, 1, 0, 0, 192, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 0, 120, 32, 1, 0, 0, 0, 0, 0, 231, 31, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 16, 145, 15, 0]
}

#[test]
fn a_card_draws_a_webp_one_of_the_apps_static_roots_serves() {
  let loader = "export async function load() {\n  return { portrait: \"/content/portraits/ada.webp\" };\n}\n";
  let image = portrait_card("{ portrait }: { portrait: string }", "<img src={portrait} width={80} height={40} />");
  let served = about_card("portrait-webp", &[("routes/about/opengraph-image.tsx", &image), ("routes/about/opengraph-image.loader.ts", loader)], |root| {
    let dir = root.join("content/portraits");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ada.webp"), portrait_webp()).unwrap();
    let config = root.join("config/fsr.common.toml");
    let text = format!("{}\n[[static]]\nroute = \"/content\"\ndir = \"{}\"\n", std::fs::read_to_string(&config).unwrap(), root.join("content").display());
    std::fs::write(&config, text).unwrap();
  });
  assert!(served == inlined_portrait_card(), "the WebP draws what the same pixels as a PNG written into the card draw");
}

fn repainted_png() -> Vec<u8> {
  vec![137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 3, 0, 0, 0, 2, 8, 2, 0, 0, 0, 18, 22, 241, 77, 0, 0, 0, 16, 73, 68, 65, 84, 120, 218, 99, 144, 147, 59, 1, 65, 12, 112, 22, 0, 57, 8, 6, 25, 12, 236, 107, 109, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130]
}

#[test]
fn a_card_kept_in_production_is_drawn_again_when_the_static_file_it_shows_changes() {
  let loader = "export async function load() {\n  return { portrait: \"/content/portraits/ada.png\" };\n}\n";
  let image = portrait_card("{ portrait }: { portrait: string }", "<img src={portrait} width={80} height={40} />");
  let root = project("portrait-kept", &[("routes/about/page.tsx", ABOUT_PAGE), ("routes/about/opengraph-image.tsx", &image), ("routes/about/opengraph-image.loader.ts", loader)]);
  let file = root.join("content/portraits/ada.png");
  std::fs::create_dir_all(file.parent().unwrap()).unwrap();
  std::fs::write(&file, portrait_png()).unwrap();
  let config = root.join("config/fsr.common.toml");
  let text = format!("{}\n[[static]]\nroute = \"/content\"\ndir = \"{}\"\n", std::fs::read_to_string(&config).unwrap(), root.join("content").display());
  std::fs::write(&config, text).unwrap();
  boot(&root);
  let mut production = Config::load(&root).unwrap();
  production.server.dev = Some(false);
  production.session.key = Some(snapfire_fsr_host::config::Secret::new("a-test-key-of-sixty-four-characters-for-the-production-boot-0123"));
  let host = Host::from_config(production).unwrap().build().unwrap();
  let (status, _, first) = get(&host, "/about/opengraph-image.png");
  assert_eq!(status, 200, "{}", String::from_utf8_lossy(&first));
  assert!(get(&host, "/about/opengraph-image.png").2 == first);
  std::fs::write(&file, repainted_png()).unwrap();
  let (status, _, second) = get(&host, "/about/opengraph-image.png");
  assert_eq!(status, 200);
  assert!(second != first, "the card shows the file as it is now");
  std::fs::remove_dir_all(&root).unwrap();
}

/// A server on loopback answering every request with `body` as a PNG, its origin and how many requests it has had.
fn image_server(body: Vec<u8>) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
  use std::io::{Read as _, Write as _};
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  let origin = format!("http://{}", listener.local_addr().unwrap());
  let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
  let counted = asked.clone();
  std::thread::spawn(move || {
    for stream in listener.incoming() {
      let Ok(mut stream) = stream else { continue };
      counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
      let mut request = Vec::new();
      let mut chunk = [0u8; 1024];
      while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
          Ok(0) | Err(_) => break,
          Ok(n) => request.extend_from_slice(&chunk[..n]),
        }
      }
      let head = format!("HTTP/1.1 200 OK\r\ncontent-type: image/png\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
      let _ = stream.write_all(head.as_bytes());
      let _ = stream.write_all(&body);
    }
  });
  (origin, asked)
}

fn remote_portrait_card(tag: &str, origin: &str, table: &str) -> Vec<u8> {
  let loader = format!("export async function load() {{\n  return {{ portrait: \"{origin}/portraits/ada.png\" }};\n}}\n");
  let image = portrait_card("{ portrait }: { portrait: string }", "<img src={portrait} width={80} height={40} />");
  about_card(tag, &[("routes/about/opengraph-image.tsx", &image), ("routes/about/opengraph-image.loader.ts", &loader)], |root| {
    let config = root.join("config/fsr.common.toml");
    let text = format!("{}\n{table}\n", std::fs::read_to_string(&config).unwrap());
    std::fs::write(&config, text).unwrap();
  })
}

#[test]
fn a_card_draws_an_image_from_an_origin_the_images_section_names() {
  let (origin, asked) = image_server(portrait_png());
  let drawn = remote_portrait_card("portrait-origin", &origin, &format!("[images]\norigins = [\"{origin}\"]"));
  assert!(drawn == inlined_portrait_card(), "the fetched image draws what the same image written into the card draws");
  assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn a_card_draws_an_image_from_the_asset_origin() {
  let (origin, asked) = image_server(portrait_png());
  let drawn = remote_portrait_card("portrait-assets", &origin, &format!("[assets]\norigin = \"{origin}\""));
  assert!(drawn == inlined_portrait_card(), "the fetched image draws what the same image written into the card draws");
  assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn a_card_asks_an_origin_the_app_does_not_name_for_nothing_and_says_which_tables_name_one() {
  let (origin, asked) = image_server(portrait_png());
  let loader = format!("export async function load() {{\n  return {{ portrait: \"{origin}/portraits/ada.png\" }};\n}}\n");
  let image = portrait_card("{ portrait }: { portrait: string }", "<img src={portrait} width={80} height={40} />");
  let root = project("portrait-unnamed", &[("routes/about/page.tsx", ABOUT_PAGE), ("routes/about/opengraph-image.tsx", &image), ("routes/about/opengraph-image.loader.ts", &loader)]);
  let host = boot(&root);
  let (status, _, bytes) = get(&host, "/about/opengraph-image.png");
  let said = String::from_utf8_lossy(&bytes).into_owned();
  assert_eq!(status, 500, "{said}");
  assert!(said.contains(&format!("`{origin}/portraits/ada.png` is on {origin}, which neither `[images] origins` nor `[assets] origin` names")), "{said}");
  assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 0);
  std::fs::remove_dir_all(&root).unwrap();
}

/// DEFECTS 1.437.
#[test]
fn a_card_drawn_in_the_requests_locale_varies_as_a_document_does() {
  use snapfire_fsr_session::CookieCodec as _;
  let key = "a-test-key-of-sixty-four-characters-for-the-production-boot-0123";
  let image = portrait_card("{ locale }: { locale: string }", "<span style={{ fontSize: 40 }}>{locale}</span>");
  let root = project("card-locale", &[("routes/about/page.tsx", ABOUT_PAGE), ("routes/about/opengraph-image.tsx", &image)]);
  let config = root.join("config/fsr.common.toml");
  let text = format!("{}\n[locales]\nsupported = [\"en\", \"fr\"]\ndefault = \"en\"\n", std::fs::read_to_string(&config).unwrap());
  std::fs::write(&config, text).unwrap();
  boot(&root);
  let mut production = Config::load(&root).unwrap();
  production.server.dev = Some(false);
  production.session.key = Some(snapfire_fsr_host::config::Secret::new(key));
  let host = Host::from_config(production).unwrap().build().unwrap();
  let ask = |path: &str, headers: &[(&str, &str)]| {
    let mut request = http::Request::get(path);
    for (name, value) in headers {
      request = request.header(*name, *value);
    }
    tokio::runtime::Runtime::new().unwrap().block_on(async {
      use http_body_util::BodyExt as _;
      let response = host.handle(request.body(Bytes::new()).unwrap()).await;
      assert_eq!(response.status().as_u16(), 200, "{path}");
      let vary: Vec<String> = response.headers().get_all("vary").iter().flat_map(|value| value.to_str().unwrap().split(',')).map(|name| name.trim().to_ascii_lowercase()).collect();
      let cache = response.headers().get("cache-control").map(|value| value.to_str().unwrap().to_owned());
      (vary, cache, response.into_body().collect().await.unwrap().to_bytes().to_vec())
    })
  };
  let card = "/about/opengraph-image.png";

  let (vary, cache, english) = ask(card, &[]);
  assert_eq!(vary, ["cookie", "accept-language"], "a request that sent the header would be answered in its language");
  assert_eq!(cache.as_deref(), Some("public, max-age=3600"));
  let (vary, _, french) = ask(card, &[("accept-language", "fr")]);
  assert_eq!(vary, ["cookie", "accept-language"], "the header chose the locale");
  assert!(french != english, "the card is drawn in the request's locale");

  let (vary, cache, prefixed) = ask("/fr/about/opengraph-image.png", &[("accept-language", "en")]);
  assert_eq!(vary, ["cookie"], "the address chose the locale");
  assert_eq!(cache.as_deref(), Some("public, max-age=3600"));
  assert!(prefixed == french);
  let (vary, _, by_cookie) = ask(card, &[("cookie", "sf_locale=fr"), ("accept-language", "en")]);
  assert_eq!(vary, ["cookie"], "the cookie chose the locale before the header was read");
  assert!(by_cookie == french);

  let session = format!("sf_session={}", snapfire_fsr_session::HmacCodec::new(key.as_bytes()).encode(&snapfire_fsr_session::SessionId("s1".to_owned())));
  let (_, cache, _) = ask(card, &[("cookie", &session)]);
  assert_eq!(cache.as_deref(), Some("private, max-age=3600"), "a card drawn for a visitor holding a session is theirs alone");
  std::fs::remove_dir_all(&root).unwrap();
}
