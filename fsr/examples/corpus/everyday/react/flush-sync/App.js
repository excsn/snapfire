import { useRef, useState } from "react";
import { flushSync } from "react-dom";

export default function App() {
  const [names, setNames] = useState(["Ada"]);
  const list = useRef(null);
  function add() {
    flushSync(() => setNames([...names, "Bo"]));
    if (list.current.children.length !== names.length + 1) throw new Error("flushSync did not render");
  }
  return (
    <>
      <button onClick={add}>Add</button>
      <ul ref={list}>
        {names.map((name, i) => (
          <li key={i}>{name}</li>
        ))}
      </ul>
    </>
  );
}
