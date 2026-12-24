import type { ReactNode } from "react";

export default function ShopLayout({ children, served }: { children: ReactNode; served: string }) {
  return (
    <div className="shop">
      <header>
        <h1>Corner shop</h1>
        <nav>
          <a href="/">Shelf</a>
          <a href="/search?q=tea">Search</a>
          <a href="/stale">Stale quote</a>
          <a href="/featured">Cached page</a>
          <a href="/featured-stale">Stale page</a>
          <a href="/warm-start">Prerendered page</a>
        </nav>
        <p className="served">
          Page served at <strong>{served}</strong> UTC
        </p>
      </header>
      <main>{children}</main>
    </div>
  );
}
