import { useState } from "react";

function Row({ title }) {
  return <i>{title} </i>;
}

function List({ items, render }) {
  const [turn, setTurn] = useState(0);
  return (
    <div>
      {items.map((item) => render(item + turn))}
      <button onClick={() => setTurn(turn + 1)}>Next</button>
    </div>
  );
}

export default function App() {
  return <List items={["a", "b"]} render={(title) => <Row key={title} title={title} />} />;
}
