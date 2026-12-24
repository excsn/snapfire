import { cached } from "@snapfire/fsr/host";
import { Island } from "@snapfire/fsr/client/react";

import type { FeaturedProps } from "@generated/client";
import RenderTrace from "@src/ui/RenderTrace";

export default cached(function Featured({ featured }: FeaturedProps) {
  return (
    <section className="panel featured">
      <h2>Featured</h2>
      <p className="explain">
        This page is <code>cached</code> for 4 seconds under the tag <code>catalog</code>. Its data comes from <code>featuredPick</code>, kept for a minute under no tag, so the run below stays put while the render memo decides whether the page renders again. A reload inside 4 seconds is a render hit. A reload after it renders again. A restock on the shelf writes <code>catalog</code>, so the next load renders again with the same data.
      </p>
      <p className="run">
        Run <strong className="count">{featured.run}</strong> computed at <strong className="at">{featured.at}</strong>
      </p>
      <p className="pick">
        {featured.name}, {featured.stock} in stock
      </p>
      <p className="render">
        This request's render of the page:{" "}
        <Island when="load">
          <RenderTrace module="routes/featured/page.tsx#default" />
        </Island>
      </p>
    </section>
  );
}, { ttl: "4s", tags: ["catalog"], scope: "shared" });
