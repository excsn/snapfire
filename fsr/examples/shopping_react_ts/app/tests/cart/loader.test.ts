import { load } from "@routes/cart/page.loader";
import { ctx, expect, test } from "@snapfire/fsr/testing";

const filament = { id: 1n, name: "PLA filament", brand: "Polymaker", category: "printing", price_cents: 2400n, stock: 12n, rating: 4.7, reviews: 1834n, description: "", tags: [], attributes: [], image: { file: "1.png", color: "#000", emoji: "x" } };
const hotend = { ...filament, id: 2n, name: "Hotend" };

test("held lines carry the catalog's rows and the held quantity", async () => {
  const c = ctx<void, "/cart">({
    session: { cart: { "2": 3n } },
    services: { shopping: { listProducts: () => [filament, hotend] } },
  });
  const { lines } = await load(c);
  expect(lines).toEqual([{ ...hotend, quantity: 3n }]);
  expect(c.trace.calls).toEqual([{ service: "shopping", method: "listProducts", args: {} }]);
});

test("an empty cart lists nothing and still asks the catalog once", async () => {
  const c = ctx<void, "/cart">({ services: { shopping: { listProducts: () => [filament] } } });
  const { lines } = await load(c);
  expect(lines).toEqual([]);
  expect(c.trace.calls).toHaveLength(1);
});

test("the delivery a visitor chose comes back from its cookie and the cart is not kept", async () => {
  const c = ctx<void, "/cart">({ cookies: { delivery: "express" }, services: { shopping: { listProducts: () => [] } } });
  const { delivery } = await load(c);
  expect(delivery).toEqual("express");
  expect(c.trace.headers).toEqual([["set", "cache-control", "private, no-store"]]);
});
