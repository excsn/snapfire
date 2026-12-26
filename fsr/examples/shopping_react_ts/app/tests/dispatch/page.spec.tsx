import { ctx, expect, load, screen, test } from "@snapfire/fsr/client/testing";

const product = { id: 1n, name: "PLA filament", brand: "Prusa", category: "printing", price_cents: 2400n, list_price_cents: 2900n, image: { file: "1.png", color: "#e8d5b5", emoji: "🧵" }, rating: 4.5, reviews: 12n, stock: 8n, description: "A spool.", tags: ["pla"], attributes: [{ name: "Weight", value: "1 kg" }] };
const stock = { product_id: 1n, on_hand: 8n, reserved: 0n, warehouse: "Prague", bins: ["A1", "B2"] };

test("the dispatch page shows the warehouse's answer once it has arrived", async () => {
  await load("/dispatch/1", { ctx: ctx({ services: { shopping: { getProduct: () => product, listProducts: () => [] }, inventory: { getStock: () => stock } } }) });
  expect(screen.getByText("Where PLA filament ships from")).toBeTruthy();
  expect(screen.getByText("8 on hand in the Prague warehouse, bin A1, B2."), "the late field is there with the rest").toBeTruthy();
  expect(screen.queryByText("Asking the warehouse…"), "and the fallback has gone").toBeNull();
  expect(screen.getByText("Back to PLA filament").getAttribute("href")).toEqual("/product/1");
});
