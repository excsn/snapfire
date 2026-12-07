import { boot, enableNavigation, live, socket } from "@snapfire/fsr/client";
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
