import { expect, load, test, userEvent } from "@snapfire/fsr/client/testing";
import { BROWSER, PAGES } from "./pages";

const page = globalThis as unknown as Record<string, unknown>;
const nothing = () => {};

/** A canvas context or an animation: every call answers another one and every field reads as one. */
const anything: unknown = new Proxy(nothing, {
  get: (_, name) => (name === "finished" ? new Promise(nothing) : name === Symbol.toPrimitive ? () => 0 : name === "then" ? undefined : anything),
  set: () => true,
  apply: () => anything,
});

class Observer {
  observe = nothing;
  unobserve = nothing;
  disconnect = nothing;
}

page.alert = nothing;
page.prompt = () => "Ada";
page.confirm = () => true;
page.scrollTo = nothing;
page.ResizeObserver ??= Observer;
page.Image ??= class {
  onload: (() => void) | null = null;
  set src(_: string) {
    queueMicrotask(() => this.onload?.());
  }
};

const element = Object.getPrototypeOf(Object.getPrototypeOf(document.createElement("div"))) as Record<string, unknown>;
for (const name of ["animate", "getContext"]) element[name] ??= () => anything;
for (const name of ["play", "pause", "load", "showModal", "show", "close", "scrollIntoView", "scrollTo", "scrollBy"]) element[name] ??= nothing;

function text(root: Element | null): string {
  const copy = root?.cloneNode(true) as Element | undefined;
  copy?.querySelectorAll("script, style, template").forEach((each) => each.remove());
  return (copy?.textContent ?? "").replace(/\s+/g, " ").trim();
}

for (const name of PAGES) {
  test(name, async () => {
    const sent = document.createElement("div");
    const document_ = await (await fetch(`/${name}`)).text();
    sent.innerHTML = document_.slice(document_.indexOf("<body"));
    const served = text(sent.querySelector("#example"));

    expect((await load(`/${name}`)).status).toBe(200);
    const live = text(document.querySelector("#example"));
    if (!BROWSER.includes(name)) expect(live, "what the browser shows is what the server sent").toBe(served);

    const buttons = () => document.querySelectorAll("#example button");
    for (let at = 0; at < buttons().length && at < 20; at++) await userEvent.click(buttons()[at]);
    if (live !== "") expect(document.querySelector("#example")?.childNodes.length, "the page is still there after its buttons were clicked").toBeGreaterThan(0);
  });
}
