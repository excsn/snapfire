# The fsr guide

This is the learning layer of fsr's documentation. The example's [README](../../examples/shopping_react_ts/README.md) gets a checkout running in four commands; the [ops console](../../examples/ops_console_react_ts/README.md) is the second example, built to exercise what the storefront never touches. Each crate's README and API reference say exactly what to type. This guide covers the part in between: how fsr handles the parts of a full-stack application, why each piece is shaped the way it is and where you can take a piece over yourself.

Every chapter answers one question, reads in one sitting and names a lab: something to do to the running example that makes the chapter's claim observable and usually lets you watch it fail too. Do the labs, since they show each claim working on the example.

## Who each chapter is for

fsr has two kinds of developer and the guide says which one it is talking to at the top of every chapter.

- **App developers** write TypeScript under `app/`: routes, loaders, actions, pages, components, schemas and tests. They never write Rust and never run Node.
- **Platform developers** write Rust against the host and the crates: overriding a body, adding a service transport, mounting the host somewhere else, extending the platform for a team.

A chapter marked **everyone** is one both need. Nothing in the app developer chapters requires reading the platform ones; the reverse is almost true: a platform developer should read 100 and 101 once, since the bodies they override are written there.

## The chapters

**Foundations:**

- [000. What fsr is made of](000-what-fsr-is-made-of.md), TypeScript as the application language, Rust as the runtime, the two artifacts that are the truth, what fsr refuses to do and the vocabulary map. Everyone.
- [001. Calling a service without a client](001-one-contract-no-client-code.md), how a service's own document becomes a typed call nobody wrote. Everyone.
- [002. How loaders and actions are lowered](002-a-body-is-data.md), why a loader is lowered rather than run, what residue is and why the report always says where a body runs. Everyone.
- [003. Server rendering without a JavaScript engine](003-rendered-where-it-is-cheapest.md), how a React page is rendered on the server with no JavaScript engine, which of its components become islands, what hydrates over them and what the browser reads instead of computing again. Everyone.
- [004. Server components without React Server Components](004-server-components-without-rsc.md), RSC taken apart into its five mechanisms and what fsr has for each, why RSC itself is rejected, the two things called an async component and why the loaded-on-demand one is in and the awaiting one is out. Everyone.

**The application:**

- [100. Routes, loaders and pages](100-routes-loaders-and-pages.md), the file conventions, params and query, the props a page receives and navigation that keeps the layout. App developers.
- [101. Actions and the session](101-actions-and-the-session.md), schemas, session defaults, guards and the cart as the worked case. App developers.
- [102. Components the server renders](102-components-the-server-renders.md), what a component may say, helpers and the standard library, `useState`, the store in place of signals, what stays in the browser, what the server computes for it and an island the server drives. App developers.
- [103. Testing a body and a page](103-testing-a-body.md), `describe`, `expect` and mock functions over a replayed body, the contract checks, the trace, page tests over a DOM with hydration, queries by role, a user at the keyboard, loading a route and clicking through it, plus `fsr test`. App developers.
- [104. Islands in another framework](104-islands-in-another-framework.md), a `.vue` file placed by a template, the plugin that compiles it with no Node, scoped styles reaching the head, why a template with no state loads no framework and the application with no React in it. App developers.
- [105. Applications without a framework](105-no-framework-at-all.md), custom elements a template writes and the browser upgrades, a value a template passes down with `createContext` and `use`, a shadow root the server renders, the store read with no adapter, htmx regions over fragments the host renders, the two events that let a library and the navigator share a document and a page written as a Tera template the host renders from the file. App developers.
- [106. Two frameworks on one page](106-two-frameworks-on-one-page.md), how islands are dispatched by module id, one store under two adapters, one router over segments from different frameworks, htmx beside them and what each one costs the page. App developers, plus anyone weighing a migration.
- [107. Moving tests from Jest or Vitest](107-moving-tests-from-jest-or-vitest.md), what carries over from a Jest, Vitest or Testing Library suite, what changes and a spec moved end to end. App developers moving a suite.
- [108. Images and fonts](108-images-and-fonts.md), an image as an import the build resizes into a `<picture>`, the catalog whose photos are a record indexed by data, a remote image through a named source, a font under `fonts/` served with a fallback sized so nothing moves, a video with its captions, the card image a shared link shows and the one table that moves every asset directory. App developers.
- [109. Tailwind and themes](109-tailwind-and-themes.md), a stylesheet that imports Tailwind built for the classes the plan renders, what the build says about a class it cannot list, a theme for the whole document chosen by a layout, a site or `theme.ts` per request, light and dark beside it and card images that draw the same classes. App developers.
- [110. MDX and markdown](110-mdx-and-markdown.md), a page or a piece of content written in MDX or markdown and lowered like any component, a page that picks a file by its data, collections an index reads, the component map, highlighted code and a file an island renders in the browser. App developers.
- [111. Values the server and browser disagree on](111-values-the-server-and-browser-disagree-on.md), a component that reads the viewer's clock, time zone, `Math.random` or `window`, why Next.js turns it into a hydration error and fsr does not, `console` calls logged on the server and left to the browser when they log such a value, `Intl` formatting that hydrates with the server's answer in every browser whatever its locale data plus the other parts of a component the browser runs. App developers.
- [112. Moving an application from Next.js](112-moving-an-application-from-nextjs.md), `fsr migrate`: where each file of an App Router or Pages Router application goes, the metadata, data functions, async components, links, images and fonts it rewrites and the notes it leaves for a person. App developers moving a Next.js application.
- [113. Moving an application from SvelteKit](113-moving-an-application-from-sveltekit.md), `fsr migrate`: where each route file goes in its own language, what a `load` becomes and what is left with a note.
- [114. Moving an application from Nuxt](114-moving-an-application-from-nuxt.md), `fsr migrate`: pages as route files, named layouts as route groups, the imports Nuxt writes for you and a fetch moved into the loader.

**The host:**

- [200. The stock host and its configuration](200-the-stock-host-and-its-configuration.md), the config ladder, what the host infers, `robots.txt` and the sitemap and the boot report. Platform developers.
- [201. Graduating to Rust](201-graduating-to-rust.md), taking one name back from the plan file and the rule that makes each override explicit. Platform developers.
- [202. Services and transports](202-services-and-transports.md), HTTP, gRPC, interceptors and why application code never sees a token. Platform developers.
- [203. Sessions and identity](203-sessions-and-identity.md), the signed cookie, the store, who the request is and where a login goes. Platform developers.
- [204. Reloading in place](204-reloading-in-place.md), the tables a request reads, what a reload swaps and what it refuses and why `fsr dev` reloads in place instead of restarting. Platform developers.
- [205. Sites](205-sites.md), a team's application built as a site, the shell that mounts it under a path, what passes between shell and site, one sitemap across them and the two ways to run a site. Everyone.
- [206. What a request did](206-what-a-request-did.md), the trace behind a slow or wrong page: the seven spans the framework opens, reading them with no collector wired, what they cost when nobody is watching and how to get them out. Everyone.
- [207. AI clients, scripts and the command line](207-ai-clients-and-the-command-line.md), `#[tool]` on a native method, the tools file the build writes, MCP over stdio and over HTTP with a token, path arguments the sandbox refuses, the same tools from a terminal, AppleScript and Shortcuts and what a client is told. Everyone.
- [208. What a request can reach](208-what-a-request-can-reach.md), what runs on the server, the readers that take a client's bytes, the bugs that have nothing to reach and what stays with the application. Everyone.
- [209. Deploying and running sites](209-deploying-and-running-sites.md), what a version is, installing or fetching it into the cache, an Isolated Site in its own process under a packed shell, sealed secrets, signed artifacts, the checks a candidate passes before it swaps in and guarding the administrative routes. Platform developers.

**Tooling:**

- [300. The build and the dev loop](300-the-build-and-the-dev-loop.md), `fsr build`, `fsr check`, `fsr dev`, `fsr serve`, prerendering with its preview in development and why `generated/` is not committed. Everyone.
- [301. Dependencies without npm](301-dependencies-without-npm.md), `fsr add`, `fsr types` and the import map. Everyone.
- [302. Imports and aliases](302-imports-and-aliases.md), the five prefixes and where each of the three readers resolves them. Everyone.
- [303. The deploy tree](303-the-deploy-tree.md), `fsr bundle`, why `serve/` is the only servable directory and how the routes a server answers stay the ones the host serves. Everyone.
- [304. Checking a deployment](304-checking-a-deployment.md), `fsr doctor`, the six checks it runs and why each one is a thing the host will not refuse to start over. Everyone.
- [305. Third-party scripts](305-third-party-scripts.md), the fixed head rows as layout meta, a library as a module the entry imports, a consent banner that loads a vendor from its callback and the deployment's own values under `[public]`. App developers.
- [306. What a page asks other origins for](306-what-a-page-asks-other-origins-for.md), every request a page sends to a host other than yours, the video embed that loads its player only on a click and the settings that keep a request on your origin. App developers.
- [307. Linting](307-linting.md), `fsr lint`, ESLint's and its plugins' rules without Node over scripts, Vue, Svelte, Markdown, MDX and Tera, FSR's own rules, `fsr.lint.toml`, presets brought over from ESLint, fixes and suppression comments. Everyone.

**The terminal:**

- [400. Terminal apps with Ink](400-terminal-apps-with-ink.md), an Ink application run by `fsr dev --terminal` with no Node, Ink's hooks written in TypeScript over a few primitives, effects with their timers and cleanups, the files, paths and environment a page reads, the processes it starts, promises and the terminal handed to another program, `fsr migrate` for an application written against Ink, then how much of Ink runs. App developers.

**The desktop:**

- [500. Desktop apps](500-desktop-apps.md), the same application in a native window, the bridge to the system's dialogs, Finder and files opened with the app, files dragged onto the window, folders and files kept across launches in the sandbox, panels of commands to copy, loopback or the scheme, a crate that opens its own window, what changes inside a packaged app, `fsr package` and releasing with `release_app`. Everyone.

And two appendices:

- [900. The parts bin](900-the-parts-bin.md), every block in every crate, one line each, grouped by what you are trying to do.
- [901. JavaScript's built-ins](901-javascripts-built-ins.md), every member of JavaScript's standard library with what a loader and a component do with it: answered on the server as node answers, left to the browser or refused at build, plus what to write in place of each refusal. App developers.

## Reading paths

**A frontend developer who knows Next or Remix:** read 000 for the vocabulary, then 100, 101, 102, 103 and 111, which is where a hydration error you are used to working around does not happen. Chapter 003 will read like the rendering model you already have, minus the engine; 004 says what became of server components and `async function Page()`. Start the project with `fsr new <dir> --with react`: a plain `fsr new` is a bare application with no framework. 102 is written for React. To bring an existing Next application over, 112 is `fsr migrate`.

**A frontend developer who writes Vue:** read 000, then 100 and 101 for the templates and bodies, then 104. Your components are islands and the pages around them are templates. 102 covers the same split for React and 106 covers what it costs to run both at once.

**A frontend developer who would rather have no framework:** read 000, then 100 and 101, then 105. Your pages are templates, your interactive pieces are elements the browser defines and your regions are fragments; 003 says why the server can render all of it. The end of 105 is for the developer who would rather write those pages in Tera than in TSX.

**A backend developer who owns the services:** read 000, then 001 and 202. Your service's OpenAPI, proto or GraphQL document is all fsr needs from you and the rest of the guide covers what the application does with it.

**A full-stack developer working in TypeScript:** read in order through the 100s, then 300, 301, 302, 303 and 304. Skip the 200s until you need to run something that is not the stock host.

**A developer who writes terminal tools with Ink:** read 000 for the vocabulary, then 400. Chapters 002, 003 and 102 explain the lowering 400 builds on. The terminal examples under `examples/` are complete applications to start from.

**A developer shipping a desktop app:** read 000, then the 100s for the application itself, then 500. Read 201 first if the app has Rust of its own. Chapter 303 covers the tree the app carries.

**A developer whose application an AI agent should use:** read 201 for native methods, then 207. Read 500 too if the application ships as a desktop app.

**A Rust developer extending the platform:** read 000, 002 and 003 for the contract you are extending, then the 200s in order, then the parts bin.

**A team that owns one part of a larger product:** read 205, then the 100s; the shell is someone else's and your site runs alone until it is mounted.

**A platform team running a shell and its sites:** read 205, then 209 for shipping versions, running an Isolated Site in its own process and the checks before a swap. Chapter 303 covers the deploy tree a version is.

**Someone evaluating fsr for a team:** read 000, 001 and 002. Those three cover the claims the rest of the guide depends on.

## A note on words

This guide says "body" for a loader or an action, "page" for a route's component and "the report" for what the build and the host print, because those are the words the tools use and this is the layer where the tools are explained. Where the industry has a different name for the same thing, [chapter 000](000-what-fsr-is-made-of.md) gives the translation.
