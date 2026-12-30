import { Children, cloneElement, useState } from "react";

function Tab({ name, chosen, onChoose }) {
  return (
    <button aria-pressed={chosen} className={chosen ? "chosen" : "other"} onClick={onChoose}>
      {name}
      {chosen ? " (open)" : ""}
    </button>
  );
}

function Tabs({ children }) {
  const [at, setAt] = useState(0);
  return (
    <div>
      {Children.map(children, (child, i) => cloneElement(child, { chosen: i === at, onChoose: () => setAt(i) }))}
      <p>{Children.count(children)} tabs</p>
    </div>
  );
}

export default function App() {
  return (
    <Tabs>
      <Tab name="One" />
      {["Two", "Three"].map((name) => (
        <Tab key={name} name={name} />
      ))}
    </Tabs>
  );
}
