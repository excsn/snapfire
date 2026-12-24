import { cached } from "@snapfire/fsr/host";
import { Island } from "@snapfire/fsr/client/react";

import type { WarmStartProps } from "@generated/client";
import RenderTrace from "@src/ui/RenderTrace";

export default cached(function WarmStart({ featured }: WarmStartProps) {
  return (
    <section className="panel warm-start">
      <h2>Featured, rendered by the build</h2>
      <p className="explain">
        This page is <code>cached</code> for 3 seconds with a <code>stale</code> window of a minute and <code>scope: "shared"</code>, so the production build renders it ahead of any request. The first load after a production boot is answered with the build's render, already stale, while the page renders again behind it. The load after that is a hit on the new render. Development reads no prerender directory, so there the first load renders the page.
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
          <RenderTrace module="routes/warm-start/page.tsx#default" />
        </Island>
      </p>
    </section>
  );
}, { ttl: "3s", stale: "1m", tags: ["catalog"], scope: "shared" });
