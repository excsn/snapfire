import type { StaleProps } from "@generated/client";

export default function Stale({ quote }: StaleProps) {
  return (
    <section className="panel stale">
      <h2>Stale quote</h2>
      <p className="explain">
        <code>teaQuote</code> is <code>cached</code> for 3 seconds with a <code>stale</code> window of a minute. Past 3 seconds the next load is answered at once with the last quote while the quote is worked out again behind it. The load after that shows the new one.
      </p>
      <p className="run">
        Run <strong className="count">{quote.run}</strong> computed at <strong className="at">{quote.at}</strong>
      </p>
      <p className="price">Assam tea is {quote.price} today</p>
    </section>
  );
}
