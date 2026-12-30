import { boot, enableNavigation, live, socket } from "@snapfire/fsr/client";
import { isDesktop, onAccessWait, pathAccess, pathWithAccess } from "@snapfire/fsr/desktop";
import { actions } from "@generated/client";
import { registerIslands } from "@generated/islands.js";

registerIslands();

boot();
enableNavigation();

const KEPT = 12;

function show(id: string, text: string): void {
  const node = document.getElementById(id);
  if (node) node.textContent = text;
}

let link = "connecting";

function linked(state: string): void {
  link = state;
  show("link", link);
}

const ticker = socket("ticker", {
  onOpen: () => {
    linked("connected");
    tell();
  },
  onClose: () => linked("reconnecting"),
  onRow: (key, value) => {
    const words = document.getElementById("words");
    if (key === "word" && words) {
      const item = document.createElement("li");
      item.textContent = String(value);
      words.append(item);
      while (words.children.length > KEPT) words.firstElementChild?.remove();
    }
    if (key === "count") {
      show("count", String(value));
      if (value === 0) words?.replaceChildren();
      else ticker.send("seen", Number(value));
    }
    if (key === "seen") show("seen", String(value));
  },
});

document.addEventListener("click", (event) => {
  if (event.target instanceof Element && event.target.closest("#reset")) ticker.send("reset", true);
});

document.addEventListener("sf:navigate", () => show("link", link));

/** Tells the backend once that the tally is on the page, which it logs under `--verbose`. */
function tell(): void {
  const tally = document.getElementById("tally");
  if (!tally || tally.dataset.told || !ticker.open()) return;
  tally.dataset.told = "1";
  ticker.send("tally", Number(tally.dataset.words));
}

document.addEventListener("sf:fill", tell);

let published = 0;
live(["clock"], {
  onTopic: () => {
    published += 1;
    show("clock", `published ${published} times, last at ${new Date().toLocaleTimeString()}`);
  },
});

/** Says under the path field whether the window will ask for a folder before it saves there. */
async function hint(path: string): Promise<void> {
  if (!isDesktop() || path === "") return show("save-hint", "");
  const access = await pathAccess(path);
  if (access.usable) return show("save-hint", "");
  show("save-hint", access.folder ? `Ticker will ask for access to ${access.folder}` : "Ticker cannot ask for that folder. Type a path in a folder inside it.");
}

document.addEventListener("input", (event) => {
  if (event.target instanceof HTMLInputElement && event.target.id === "save-path") void hint(event.target.value);
});

document.addEventListener("submit", async (event) => {
  const form = event.target;
  if (!(form instanceof HTMLFormElement) || form.id !== "save") return;
  event.preventDefault();
  const field = form.elements.namedItem("path");
  if (!(field instanceof HTMLInputElement) || field.value === "") return;
  try {
    // In the window the path comes back in another folder when the person chose one.
    const path = isDesktop() ? await pathWithAccess(field.value, { reason: "To save the ticker's count" }) : field.value;
    if (!path) return show("save-said", "No folder was chosen, so nothing was saved.");
    field.value = path;
    show("save-hint", "");
    const saved = await actions.$root.save({ path });
    show("save-said", `Saved ${saved.words} words at ${saved.path}`);
  } catch (e) {
    show("save-said", (e as Error).message);
  }
});

// A sandboxed window asks by itself when an AI client calls `folders_request` or an action calls a native with a path the app cannot reach.
onAccessWait((wait) => show("save-hint", wait.waiting ? `Waiting for access to ${wait.folders[0]}` : ""));
