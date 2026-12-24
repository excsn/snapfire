import type { RootProps } from "@generated/client";

export default function Shelf({ shelf, csrf_token, action_notice }: RootProps) {
  return (
    <section className="panel shelf">
      <h2>The shelf</h2>
      <p className="explain">
        <code>shelfReport</code> is <code>cached</code> for 5 seconds under the tag <code>catalog</code>. A reload inside that window shows the same run. Restocking calls a method that writes <code>catalog</code>, so the next load runs it again.
      </p>
      <p className="run">
        Run <strong className="count">{shelf.run}</strong> computed at <strong className="at">{shelf.at}</strong>
      </p>
      {action_notice ? <p className="notice">{action_notice}</p> : null}
      <table>
        <thead>
          <tr>
            <th>Product</th>
            <th>Stock</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {shelf.products.map((product) => (
            <tr key={product.sku}>
              <td>{product.name}</td>
              <td className="stock">{product.stock}</td>
              <td>
                <form method="post" action="/_sf/action/$root.restock">
                  <input type="hidden" name="_csrf" value={csrf_token ?? ""} />
                  <input type="hidden" name="sku" value={product.sku} />
                  <button className={`restock-${product.sku}`}>Restock</button>
                </form>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="units">{shelf.units} units on the shelf</p>
    </section>
  );
}
