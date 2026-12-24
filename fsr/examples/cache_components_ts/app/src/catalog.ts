import { cached } from "@snapfire/fsr/host";
import type { Ctx } from "@snapfire/fsr/host";

export const shelfReport = cached(async (services: Ctx["services"]) => {
  const shelf = await services.catalog.listShelf();
  const units = shelf.products.reduce((n, product) => n + product.stock, 0);
  return { products: shelf.products, units, run: shelf.run, at: shelf.at };
}, { ttl: "5s", tags: ["catalog"], scope: "shared" });

export const teaQuote = cached(async (services: Ctx["services"]) => {
  const quote = await services.catalog.quote();
  return { price: `£${(quote.pence / 100).toFixed(2)}`, run: quote.run, at: quote.at };
}, { ttl: "3s", stale: "1m", scope: "shared" });

export const featuredPick = cached(async (services: Ctx["services"]) => {
  const featured = await services.catalog.featured();
  return { name: featured.product.name, stock: featured.product.stock, run: featured.run, at: featured.at };
}, { ttl: "1m", scope: "shared" });
