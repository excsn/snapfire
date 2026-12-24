import type { Ctx } from "@snapfire/fsr/host";

import { featuredPick } from "@src/catalog";

export async function load({ services }: Ctx) {
  return { featured: await featuredPick(services) };
}
