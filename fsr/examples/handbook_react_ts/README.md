# handbook_react_ts

A documentation site with no server, written mostly in MDX. Four routes, no backend, nothing on any plan that reads the request, so every route is fixed and the whole site is files. It has no `src/main.rs`, since it has no app to serve. Its Rust is two programs `config/fsr.common.toml` names. `contents/`, the `[build] before`, runs ahead of the app build and writes `app/src/chapters.ts`, the chapter list, from each doc page's `title` and `order`. `generate/`, the `[build] after`, runs once the app is built: it builds the host, writes every route and every static root into `site/` and exits. What serves the directory afterwards is not its business.

It exists to prove that a different deployment is a different build of the same framework rather than a different framework: the routes, the loaders, the layout and the islands are written exactly as the storefront's are.

## Running it

```sh
fsr build app                           # contents/ writes the chapter list, the app builds, then generate/ writes site/
cd site && python3 -m http.server 32110
```

`site/` is the whole thing: a document and a payload per route, plus every static root the configuration names copied in, so the client bundle, the vendored React and the stylesheet sit where the documents ask for them. It is written beside the app rather than under it, since one of those roots is `app/dist` itself.

`fsr dev app` is the authoring loop: the stock host serves the app with the live refresh. Every rebuild on save runs `contents/` ahead of the app and `generate/` after it, so a new chapter reaches the masthead and `site/` follows the edit. Both read MDX with fsr's default features.

## What it holds

| Path | What it is |
| --- | --- |
| `/` | three cards from a loader that reads a module constant |
| `/install` | `routes/(docs)/install/page.mdx`: the commands read from its loader's data as `props`, then a highlighted code block |
| `/faq` | `routes/(docs)/faq/page.md`: markdown with its title in YAML frontmatter and a GFM table |
| `/robots.txt` | `app/public/robots.txt`, copied to the top of `site/` under its own name |
| `/tips` | `routes/(docs)/tips/page.mdx`: an `export default` layout, a task list, a footnote and an island that renders `content/tip.mdx` in the browser |

The three doc pages sit in `routes/(docs)/`, a group: the directory adds nothing to their URLs and its `layout.tsx` puts a contents list beside each of them and not beside the home page. The list and the masthead's links both come from `app/src/chapters.ts`, which `contents/` writes; it is committed, so a checkout builds before the first `fsr build`. The home page and `/install` take their data from `app/src/content.ts` through an ordinary `page.loader.ts`. A loader that calls no service is still a loader: it lowers, it runs in Rust and its return type is what types the page's props. `mdx-components.tsx` maps every page's second-level headings to a component with an anchor and wraps each page in `div.page.prose`; `styles/code.css` from `fsr use app mdx` colours the highlighted code.

## What a static host does and does not give you

The documents are complete and self-contained: markup rendered by the server, the title the route's `meta` returned, one stylesheet and one module script, every reference under `/static` or a plain path. Nothing points at a host and no development endpoint is baked in.

Client navigation is the part that depends on what serves the files. The navigator asks for `/faq?__payload`, which is why `prerender` writes an `index.payload` beside every `index.html`. A host that maps that query to the file, which the stock host does, gives client-side navigation over a directory of files. A static host that ignores the query returns the document instead, the payload fails to parse and the navigator falls back to a full page load, so links keep working and nothing breaks. Islands still hydrate either way.

## Tests

`cargo test -p handbook_react_ts`, in `generate/`: that every route is prerenderable and none is left out, that the whole site is written as documents and payloads, that a written document carries the page's markup, its own title and no reference to a host and that a render with a session full of junk is byte for byte the render without one.

`fsr test app`: the home page's cards come from the loader's constant, the layout wraps every page, the `(docs)` group's layout wraps the doc pages and not the home page, the MDX page reads its loader's data and highlights its code, the markdown page is titled by its frontmatter, `/tips` keeps its own layout in place of the wrapper and the tip island renders `content/tip.mdx` in the browser on a click.

Checked in a browser over `python3 -m http.server`: every document and every asset answers, the client modules included, since `prerender` writes them beside the documents, the page hydrates with an empty console and following a link lands on the next page with its own title.

The cover on the index is an imported image: the prerender writes its variants under `site/static/js/app/src/img/` beside the hashed original and the preload into `index.html`, so a static host serves a `<picture>` the same way the stock host would. The same file sits at the foot of the page as a plain `img` and stays one: the configuration sets `[images] rewrite = false`, so a plain element is left as written and only `Picture` makes a `<picture>`.
