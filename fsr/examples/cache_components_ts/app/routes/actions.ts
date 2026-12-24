import { action, notice } from "@snapfire/fsr/host";
import type { ActionCtx } from "@snapfire/fsr/host";

export const restock = action(async ({ input, services }: ActionCtx<{ sku: string }>) => {
  const product = await services.catalog.restock({ sku: input.sku });
  notice(`${product.name} restocked to ${product.stock}`);
});
