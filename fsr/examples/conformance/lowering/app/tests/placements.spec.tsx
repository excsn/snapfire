import { describe, expect, fireEvent, load, settle, test } from "@snapfire/fsr/client/testing";

const rows = () => Array.from(document.querySelectorAll(".swap .rows .row span")).map((el) => el.textContent);
const counted = () => Array.from(document.querySelectorAll(".swap .counted")).map((el) => el.textContent);

const first = ["first quality", "first progressive", "first chroma", "first smoothing"];
const second = ["second lossless", "second quality", "second effort", "second alpha"];

describe("the placements page", () => {
  test("a branch that swaps one fragment of component placements for another renders only the new fragment's rows, each way and again", async () => {
    await load("/placements");
    await settle();
    expect(rows()).toEqual(first);
    for (const expected of [second, first, second, first]) {
      await fireEvent.click(document.querySelector(".swap .flip")!);
      await settle();
      expect(rows()).toEqual(expected);
    }
  });

  test("a keyed placement keeps its key, so a reordered list moves each item with its state", async () => {
    await load("/placements");
    await settle();
    await fireEvent.click(document.querySelectorAll(".swap .counted")[0]!);
    await fireEvent.click(document.querySelectorAll(".swap .counted")[2]!);
    await fireEvent.click(document.querySelectorAll(".swap .counted")[2]!);
    await settle();
    expect(counted()).toEqual(["a 1", "b 0", "c 2"]);
    await fireEvent.click(document.querySelector(".swap .reverse")!);
    await settle();
    expect(counted()).toEqual(["c 2", "b 0", "a 1"]);
  });
});
