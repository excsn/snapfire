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

const words = document.getElementById("words");
if (words) {
  const ticker = socket("ticker", {
    onOpen: () => show("link", "connected"),
    onClose: () => show("link", "reconnecting"),
    onRow: (key, value) => {
      if (key === "word") {
        const item = document.createElement("li");
        item.textContent = String(value);
        words.append(item);
        while (words.children.length > KEPT) words.firstElementChild?.remove();
      }
      if (key === "count") {
        show("count", String(value));
        if (value === 0) words.replaceChildren();
        else ticker.send("seen", Number(value));
      }
      if (key === "seen") show("seen", String(value));
    },
  });
  document.getElementById("reset")?.addEventListener("click", () => ticker.send("reset", true));

  let published = 0;
  live(["clock"], {
    onTopic: () => {
      published += 1;
      show("clock", `published ${published} times, last at ${new Date().toLocaleTimeString()}`);
    },
  });
}
