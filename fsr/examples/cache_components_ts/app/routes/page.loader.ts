import type { Ctx } from "@snapfire/fsr/host";

import { shelfReport } from "@src/catalog";

export async function load({ services }: Ctx) {
  return { shelf: await shelfReport(services) };
}
