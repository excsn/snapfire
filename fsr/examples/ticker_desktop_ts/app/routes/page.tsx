import { Link } from "@snapfire/fsr/components";

export default function Index() {
  return (
    <section className="ticker">
      <h1>Ticker</h1>
      <p>
        The backend pushes a word a second to the socket topic <code>ticker</code>. Nothing on this page asks for one.
      </p>
      <p className="status">
        <span id="link">connecting</span>, <span id="count">0</span> words pushed, the backend heard this page show word <span id="seen">0</span>
      </p>
      <ol id="words" className="words"></ol>
      <p>
        Live topic <code>clock</code>: <span id="clock">not published yet</span>
      </p>
      <button id="reset" type="button">
        Start over
      </button>
      <p>
        <Link href="/about">About this page</Link>
      </p>
    </section>
  );
}
