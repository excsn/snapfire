import type { Ctx } from "@snapfire/fsr/host";

export async function load({ services, query }: Ctx) {
  return { found: await services.catalog.search({ q: query.q ?? "" }) };
}
