import { cached } from "@snapfire/fsr/host";
import { Island } from "@snapfire/fsr/client/react";

import type { FeaturedStaleProps } from "@generated/client";
import RenderTrace from "@src/ui/RenderTrace";

export default cached(function FeaturedStale({ featured }: FeaturedStaleProps) {
  return (
    <section className="panel featured-stale">
      <h2>Featured, served stale</h2>
      <p className="explain">
        This page is <code>cached</code> for 3 seconds with a <code>stale</code> window of a minute. Past 3 seconds the next load is answered with the last render while the page renders again behind it, so that load reads as a hit. The load after that is a hit on the new render.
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
          <RenderTrace module="routes/featured-stale/page.tsx#default" />
        </Island>
      </p>
    </section>
  );
}, { ttl: "3s", stale: "1m", tags: ["catalog"], scope: "shared" });
