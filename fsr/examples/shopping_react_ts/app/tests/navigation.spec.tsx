import { enableNavigation, navigate } from "@snapfire/fsr/client";
import { ctx, expect, fireEvent, load, screen, settle, spyOn, test } from "@snapfire/fsr/client/testing";

const filament = { id: 1n, name: "PLA filament", brand: "Prusa", category: "printing", price_cents: 2400n, list_price_cents: 2900n, image: { file: "1.png", color: "#e8d5b5", emoji: "🧵" }, rating: 4.5, reviews: 12n, stock: 5n, description: "A spool.", tags: ["pla"], attributes: [] };

test("a click from the catalog to the cart swaps the page and keeps the document", async () => {
  const c = ctx({ session: { cart: { "1": 2n } }, services: { shopping: { listProducts: () => [filament] } } });
  await load("/", { ctx: c });
  const app = document.getElementById("app");
  expect(app, "the shell mounted the page under #app").toBeTruthy();
  expect(screen.getByText("Today's picks")).toBeTruthy();
  expect(document.querySelector('sf-i[data-sf-module="routes/page.tsx#default"]'), "the catalog is composition: its cards are the islands").toBeNull();

  await fireEvent.click(screen.getByLabelText("Cart, 2 items"));

  expect(location.pathname).toEqual("/cart");
  expect(document.getElementById("app"), "the shell's DOM survived the navigation").toBe(app);
  expect(screen.queryByText("Today's picks")).toBeNull();
  expect(screen.getByText("Shopping cart")).toBeTruthy();
  expect(document.querySelector('sf-i[data-sf-module="routes/cart/page.island0.tsx#default"][data-sf-mounted]'), "the cart's island hydrated in place").toBeTruthy();
  expect(
    c.trace.calls.map((call) => call.method),
    "each page's loader and the promo slot's ran once per document, through the mocks",
  ).toEqual(["listProducts", "listProducts", "listProducts", "listProducts"]);
});

test("a click on a streamed route shows its fallback, then the fill when the resolution lands", async () => {
  const stock = { product_id: 1n, on_hand: 5n, reserved: 0n, warehouse: "Prague", bins: ["A1"] };
  const c = ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament], getProduct: () => filament }, inventory: { getStock: () => stock } } });
  await load("/", { ctx: c });
  const whole = await (await fetch("/product/1?__payload")).text();
  const cut = whole.indexOf("\nS ");
  expect(cut !== -1, "the product page streams behind its loading module").toBeTruthy();
  document.body.insertAdjacentHTML("beforeend", '<a id="view" href="/product/1" data-sf-full>view</a>');
  const encoder = new TextEncoder();
  let release = () => {};
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  const chunks = [async () => encoder.encode(whole.slice(0, cut + 1)), async () => gate.then(() => encoder.encode(whole.slice(cut + 1)))];
  const read = async () => {
    const next = chunks.shift();
    return next ? { done: false, value: await next() } : { done: true, value: undefined };
  };
  const real = globalThis.fetch;
  globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
    if (!String(input).includes("__payload")) return real(input, init);
    return Promise.resolve({ ok: true, status: 200, headers: { get: () => null }, body: { getReader: () => ({ read }) } } as unknown as Response);
  }) as typeof fetch;
  try {
    await fireEvent.click(document.getElementById("view")!);
    expect(location.pathname, "history moved with the eager wave").toEqual("/product/1");
    expect(document.querySelectorAll(".skeleton").length, "the loading module's fallback shows while the resolution is out").toEqual(4);
    expect(document.querySelector("main.product h1")).toBeNull();
    release();
    await settle();
    expect(document.querySelectorAll(".skeleton").length, "the resolution replaced the fallback").toEqual(0);
    expect(document.querySelector("main.product h1")?.textContent).toEqual("PLA filament");
    expect(document.querySelector('sf-i[data-sf-module="routes/product/[id]/page.island0.tsx#default"][data-sf-mounted]'), "the page's island hydrated once its resolution landed").toBeTruthy();
  } finally {
    globalThis.fetch = real;
  }
});

test("a route nothing matches falls back to a full load", async () => {
  const c = ctx({ services: { shopping: { listProducts: () => [] } } });
  await load("/", { ctx: c });
  document.body.insertAdjacentHTML("beforeend", '<a id="nowhere" href="/nowhere">x</a>');
  await fireEvent.click(document.getElementById("nowhere")!);
  expect(location.pathname, "location.assign took over").toEqual("/nowhere");
});

test("a link to a fragment of the page it is on scrolls to the element without fetching", async () => {
  const c = ctx({ session: { cart: { "1": 2n } }, services: { shopping: { listProducts: () => [filament] } } });
  await load("/", { ctx: c });
  const target = document.createElement("div");
  target.id = "picks";
  document.body.append(target);
  const link = document.createElement("a");
  link.setAttribute("href", "#picks");
  link.textContent = "to the picks";
  document.body.append(link);
  const scrolled = spyOn(target, "scrollIntoView");
  const fetched = spyOn(globalThis, "fetch");
  await fireEvent.click(link);
  expect(location.pathname + location.hash).toEqual("/#picks");
  expect(scrolled).toHaveBeenCalledTimes(1);
  expect(fetched, "the page is already showing").not.toHaveBeenCalled();
  fetched.mockRestore();
});

test("a link to a fragment of another page scrolls to the element it names once the page is in", async () => {
  const c = ctx({ session: { cart: { "1": 2n } }, services: { shopping: { listProducts: () => [filament] } } });
  await load("/", { ctx: c });
  const app = document.getElementById("app")!;
  const link = document.createElement("a");
  link.setAttribute("href", "/cart#app");
  link.textContent = "to the cart";
  document.body.append(link);
  const scrolled = spyOn(app, "scrollIntoView");
  const top = spyOn(window, "scrollTo");
  await fireEvent.click(link);
  expect(location.pathname + location.hash).toEqual("/cart#app");
  expect(screen.getByText("Shopping cart")).toBeTruthy();
  expect(scrolled).toHaveBeenCalledTimes(1);
  expect(top, "rather than to the top").not.toHaveBeenCalled();
  top.mockRestore();
});

const CARD = 'sf-i[data-sf-module="src/ui/ProductCard.tsx#ProductCard"]';

test("a click that changes only the query keeps the page's islands and morphs the page around them", async () => {
  await load("/", { ctx: ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament] } } }) });
  const island = document.querySelector(CARD);
  expect(island, "a card is placed").toBeTruthy();
  const chip = document.querySelectorAll("a.chip")[1];
  const href = chip.getAttribute("href") ?? "";
  await fireEvent.click(chip);
  expect(location.pathname + location.search).toEqual(href);
  expect(document.querySelector(CARD), "the card is the island that was there").toBe(island);
  expect(document.querySelector("a.chip-active")?.getAttribute("href"), "and the page shows the category it was sent").toEqual(href);
});

test("a navigation told not to keep replaces the page's islands and one told to replace adds no history entry", async () => {
  await load("/", { ctx: ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament] } } }) });
  const island = document.querySelector(CARD);
  const entries = history.length;
  await navigate("/?category=printing", true, { keep: false, replace: true });
  expect(location.pathname + location.search).toEqual("/?category=printing");
  expect(document.querySelector(CARD), "a card is placed").toBeTruthy();
  expect(document.querySelector(CARD), "and it is a new one").not.toBe(island);
  expect(history.length, "in place of the entry it moved from").toEqual(entries);
});

test("a link that says not to keep replaces the page's islands on a change of query", async () => {
  await load("/", { ctx: ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament] } } }) });
  const island = document.querySelector(CARD);
  expect(island, "a card is placed").toBeTruthy();
  const chip = document.querySelectorAll("a.chip")[1];
  const href = chip.getAttribute("href") ?? "";
  chip.setAttribute("data-sf-keep", "false");
  await fireEvent.click(chip);
  expect(location.pathname + location.search).toEqual(href);
  expect(document.querySelector(CARD), "a new card in place of the one that was there").toBeTruthy();
  expect(document.querySelector(CARD), "not the one that was there").not.toBe(island);
});

test("a navigation told not to scroll leaves the window where it was", async () => {
  await load("/", { ctx: ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament] } } }) });
  const top = spyOn(window, "scrollTo");
  await navigate("/?category=printing", true, { scroll: false });
  expect(location.pathname + location.search).toEqual("/?category=printing");
  expect(top, "not to the top").not.toHaveBeenCalled();
  await navigate("/", true);
  expect(top, "while a navigation left to itself still goes to the top").toHaveBeenCalledTimes(1);
  top.mockRestore();
});

test("navigating back and forth before the islands finish hydrating patches them without throwing hydration away", async () => {
  await load("/", { ctx: ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament] } } }) });
  await navigate("/cart");
  await navigate("/");
  await navigate("/cart");
  await navigate("/");
  await settle();
  expect(location.pathname).toEqual("/");
  expect(screen.getByText("Today's picks")).toBeTruthy();
});

test("the script the root layout declares is loaded once across navigations", async () => {
  const g = globalThis as { requestIdleCallback?: unknown };
  const before = g.requestIdleCallback;
  g.requestIdleCallback = (cb: () => void) => cb();
  try {
  await load("/", { ctx: ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament] } } }) });
  const analytics = () => Array.from(document.querySelectorAll<HTMLScriptElement>("script[src]")).filter((s) => s.src.endsWith("/static/demo/analytics.js"));
  expect(document.querySelector('script[type="text/plain"][data-sf-script="idle"][data-src="/static/demo/analytics.js"]'), "the document carries the row as an inert marker").toBeTruthy();
  await settle();
  expect(analytics().length, "loaded once the page is idle").toEqual(1);
  await navigate("/cart");
  await settle();
  await navigate("/");
  await settle();
  expect(analytics().length, "each navigation's head row names it again and nothing is added").toEqual(1);
  } finally {
    g.requestIdleCallback = before;
  }
});

/** A stand-in for `document.startViewTransition` that records each call and runs the update the way a browser does: after the call returns. */
function fakeTransitions(): { calls: string[]; restore: () => void } {
  const doc = document as unknown as { startViewTransition?: unknown };
  const before = doc.startViewTransition;
  const calls: string[] = [];
  doc.startViewTransition = (update: () => void) => {
    calls.push(location.pathname);
    const updateCallbackDone = Promise.resolve().then(update);
    return { updateCallbackDone, finished: updateCallbackDone, ready: updateCallbackDone, skipTransition() {} };
  };
  return { calls, restore: () => (doc.startViewTransition = before) };
}

test("a navigation swaps the page inside a view transition when the document asks for them", async () => {
  await load("/", { ctx: ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament] } } }) });
  const fake = fakeTransitions();
  try {
    await navigate("/cart");
    await settle();
    expect(fake.calls, "off by default").toEqual([]);
    enableNavigation({ transitions: true });
    await navigate("/");
    await settle();
    expect(fake.calls, "the transition started while the old page was still showing").toEqual(["/cart"]);
    expect(location.pathname).toEqual("/");
    expect(screen.getByText("Today's picks"), "the update swapped the page").toBeTruthy();
    await navigate("/cart", true, { transition: false });
    await settle();
    expect(fake.calls.length, "a navigation that says not to swaps at once").toEqual(1);
    document.body.insertAdjacentHTML("beforeend", '<a id="plain" href="/" data-sf-transition="none">home</a>');
    await fireEvent.click(document.getElementById("plain")!);
    await settle();
    expect(location.pathname).toEqual("/");
    expect(fake.calls.length, "so does a link that says none").toEqual(1);
  } finally {
    enableNavigation({ transitions: false });
    fake.restore();
  }
});

test("a navigation skips the view transition when the visitor prefers reduced motion", async () => {
  await load("/", { ctx: ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament] } } }) });
  const fake = fakeTransitions();
  const g = globalThis as { matchMedia?: unknown };
  const before = g.matchMedia;
  g.matchMedia = (query: string) => ({ matches: query.includes("reduce"), media: query });
  try {
    enableNavigation({ transitions: true });
    await navigate("/cart");
    expect(location.pathname).toEqual("/cart");
    expect(fake.calls, "no transition for a visitor who asked for less motion").toEqual([]);
  } finally {
    enableNavigation({ transitions: false });
    g.matchMedia = before;
    fake.restore();
  }
});

test("a streamed page's head rows land with its resolution", async () => {
  const stock = { product_id: 1n, on_hand: 5n, reserved: 0n, warehouse: "Prague", bins: ["A1"] };
  const c = ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament], getProduct: () => filament }, inventory: { getStock: () => stock } } });
  await load("/", { ctx: c });
  document.body.insertAdjacentHTML("beforeend", '<a id="view" href="/product/1" data-sf-full>view</a>');
  await fireEvent.click(document.getElementById("view")!);
  await settle();
  const card = (property: string) => document.head.querySelector(`meta[property="${property}"]`)?.getAttribute("content");
  expect(card("og:type"), "the page's row, from its late H row").toEqual("product");
  expect(card("og:title"), "the derived card follows the late title").toEqual("PLA filament · Shopping");
});

test("a link that saves a file or opens elsewhere is the browser's", async () => {
  const c = ctx({ session: { cart: {} }, services: { shopping: { listProducts: () => [filament] } } });
  await load("/", { ctx: c });
  const real = globalThis.fetch;
  const asked: string[] = [];
  globalThis.fetch = ((input: RequestInfo | URL, init?: RequestInit) => {
    asked.push(String(input));
    return real(input, init);
  }) as typeof fetch;
  try {
    for (const [attribute, value, ours] of [["download", "", false], ["download", "cart.csv", false], ["target", "_blank", false], ["target", "report", false], ["target", "_self", true]] as const) {
      asked.length = 0;
      document.body.insertAdjacentHTML("beforeend", `<a id="probe" href="/cart?from=${attribute}${value}" ${attribute}="${value}">go</a>`);
      const link = document.getElementById("probe")!;
      await fireEvent.mouseOver(link);
      const click = new MouseEvent("click", { bubbles: true, cancelable: true });
      link.dispatchEvent(click);
      await settle();
      expect(click.defaultPrevented, `the navigator takes a click on ${attribute}="${value}"`).toEqual(ours);
      expect(asked.length > 0, `a payload is asked for ${attribute}="${value}"`).toEqual(ours);
      link.remove();
    }
  } finally {
    globalThis.fetch = real;
  }
});
