import { ctx, expect, fireEvent, load, screen, settle, test } from "@snapfire/fsr/client/testing";

const order = { id: 5001n, total_cents: 7200n, lines: [{ product_id: 1n, name: "PLA filament", quantity: 2n, line_cents: 4800n }] };

const visit = () => load("/order/5001", { ctx: ctx({ session: { cart: {} }, services: { shopping: { getOrder: () => order, listProducts: () => [] } } }) });

async function leaveByCart(activity: string | null) {
  await visit();
  await settle();
  const heading = screen.getByText("Order #5001 placed");
  await fireEvent.click(screen.getByText("Show contact options"));
  const cart = screen.getByLabelText("Cart, 0 items");
  if (activity !== null) cart.setAttribute("data-sf-activity", activity);
  await fireEvent.click(cart);
  await settle();
  expect(location.pathname).toEqual("/cart");
  expect(document.querySelector("h1")?.textContent, "the cart page is shown").not.toEqual("Order #5001 placed");
  return heading;
}

test("with activity off, a step back to a page a data-sf-activity link held puts it back", async () => {
  const heading = await leaveByCart("");
  history.back();
  await settle();
  expect(location.pathname).toEqual("/order/5001");
  expect(screen.getByText("Order #5001 placed"), "the held markup came back").toBe(heading);
  expect(screen.getByText("help@snapfire.shop"), "with the island's state").toBeTruthy();
});

test("with activity off, the steps back and forth across a held page keep holding both pages", async () => {
  const heading = await leaveByCart("");
  history.back();
  await settle();
  expect(location.pathname).toEqual("/order/5001");
  history.forward();
  await settle();
  expect(location.pathname).toEqual("/cart");
  history.back();
  await settle();
  expect(location.pathname).toEqual("/order/5001");
  expect(screen.getByText("Order #5001 placed"), "the order page was held again on the step forward").toBe(heading);
  expect(screen.getByText("help@snapfire.shop"), "with the island's state").toBeTruthy();
});

test("with activity off, a step back to a page no link held renders it afresh", async () => {
  const heading = await leaveByCart(null);
  history.back();
  await settle();
  expect(location.pathname).toEqual("/order/5001");
  const fresh = screen.getByText("Order #5001 placed");
  expect(fresh !== heading, "a new heading").toBeTruthy();
  expect(document.body.textContent?.includes("help@snapfire.shop"), "the island starts from its first state").toEqual(false);
});
