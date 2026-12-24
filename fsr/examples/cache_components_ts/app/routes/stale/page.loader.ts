import type { Ctx } from "@snapfire/fsr/host";

import { teaQuote } from "@src/catalog";

export async function load({ services }: Ctx) {
  return { quote: await teaQuote(services) };
}
