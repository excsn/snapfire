import type { SearchProps } from "@generated/client";

export default function Search({ found }: SearchProps) {
  return (
    <section className="panel search">
      <h2>Search</h2>
      <p className="explain">
        The loader reads <code>q</code> and calls <code>catalog.search</code>, whose contract caches it for a minute. The host keeps one answer per value of <code>q</code>, so each word runs once and a word seen before is answered from memory.
      </p>
      <form method="get" action="/search">
        <input name="q" defaultValue={found.q} />
        <button>Search</button>
      </form>
      <p className="words">
        <a href="/search?q=tea">tea</a> <a href="/search?q=jam">jam</a> <a href="/search?q=o">o</a>
      </p>
      <p className="run">
        Run <strong className="count">{found.run}</strong> computed at <strong className="at">{found.at}</strong> for <strong className="q">{found.q}</strong>
      </p>
      <ul>
        {found.products.map((product) => (
          <li key={product.sku}>{product.name}</li>
        ))}
      </ul>
    </section>
  );
}
