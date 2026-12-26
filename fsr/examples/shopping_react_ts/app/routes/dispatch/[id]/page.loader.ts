import type { Ctx, DataOf, MetaCtx } from "@snapfire/fsr/host";

export async function load({ params, services }: Ctx<"/dispatch/{id}">) {
  const product = await services.shopping.getProduct({ id: BigInt(params.id) });
  const level = services.inventory.getStock({ product_id: BigInt(params.id) });
  return { product, level };
}

export const meta = ({ data }: MetaCtx<DataOf<typeof load>>) => ({
  title: `Where ${data.product.name} ships from · Shopping`,
});
