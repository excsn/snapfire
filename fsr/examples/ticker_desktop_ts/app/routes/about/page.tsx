import { Link } from "@snapfire/fsr/components";

export default function About() {
  return (
    <section className="ticker">
      <h1>About</h1>
      <p>This page was reached without loading a new document. The panel below was asked for again and filled in when the backend answered.</p>
      <p>
        <Link href="/">Back to the ticker</Link>
      </p>
    </section>
  );
}
