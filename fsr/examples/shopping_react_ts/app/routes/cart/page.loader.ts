import type { Ctx } from "@snapfire/fsr/host";

export async function load({ session, services, cookies, response }: Ctx<"/cart">) {
  response.headers.set("cache-control", "private, no-store");
  const catalog = await services.shopping.listProducts({});
  const lines = catalog
    .filter((p) => session.cart[String(p.id)])
    .map((p) => ({ ...p, quantity: session.cart[String(p.id)] }));
  return { lines, delivery: cookies.get("delivery")?.value ?? "standard" };
}
