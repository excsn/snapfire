import { useState } from "react";

function Panel({ title, children }) {
  const [open, setOpen] = useState(true);
  return (
    <section>
      <button onClick={() => setOpen(!open)}>{title}</button>
      {open && children}
    </section>
  );
}

function Loader({ busy, children }) {
  return <p>{busy ? "Loading" : children}</p>;
}

function Maybe(props) {
  return props.show ? props.children : null;
}

function Frame({ children }) {
  return (
    <div>
      {children ?? "empty"} {children || <i>none</i>} {children ? "has" : "no"}
    </div>
  );
}

export default function App() {
  return (
    <Panel title="Notes">
      <Loader busy={false}>ready </Loader>
      <Maybe show>shown</Maybe>
      <Maybe>hidden</Maybe>
      <Frame>a</Frame>
      <Frame />
    </Panel>
  );
}
