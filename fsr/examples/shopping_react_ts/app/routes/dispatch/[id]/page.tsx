import { Suspense } from "react";

import { Await } from "@snapfire/fsr/client/react";

import type { DispatchIdProps } from "@generated/client";

export default function Dispatch({ product, level }: DispatchIdProps) {
  return (
    <main className="page dispatch">
      <h1>Where {product.name} ships from</h1>
      <p className="lede">The warehouse is a service of its own. The page does not wait for it: the line below arrives when it answers.</p>
      <Suspense fallback={<p className="dispatch-shelf dispatch-waiting">Asking the warehouse…</p>}>
        <Await resolve={level}>
          {(stock) => (
            <p className="dispatch-shelf">
              {Number(stock.on_hand)} on hand in the {stock.warehouse} warehouse, bin {stock.bins.join(", ")}.
            </p>
          )}
        </Await>
      </Suspense>
      <a className="btn" href={`/product/${String(product.id)}`}>
        Back to {product.name}
      </a>
    </main>
  );
}
