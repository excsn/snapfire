import type { Ctx } from "@snapfire/fsr/host";

export async function load({ services }: Ctx) {
  const tally = await services.almanac.getTally();
  return { tally };
}
