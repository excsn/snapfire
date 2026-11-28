import { useState } from "react";

function Slider({ label }: { label: string }) {
  return (
    <label className="row">
      <span>{label}</span>
      <input type="range" />
    </label>
  );
}

function Tick({ label }: { label: string }) {
  return (
    <label className="row">
      <input type="checkbox" />
      <span>{label}</span>
    </label>
  );
}

function Counted({ name }: { name: string }) {
  const [count, setCount] = useState(0);
  return (
    <button className="counted" onClick={() => setCount(count + 1)}>
      {name} {count}
    </button>
  );
}

function Rows({ kind }: { kind: string }) {
  switch (kind) {
    case "first":
      return (
        <>
          <Slider label="first quality" />
          <Tick label="first progressive" />
          <label className="row">
            <span>first chroma</span>
          </label>
          <Slider label="first smoothing" />
        </>
      );
    default:
      return (
        <>
          <Tick label="second lossless" />
          <Slider label="second quality" />
          <Slider label="second effort" />
          <Slider label="second alpha" />
        </>
      );
  }
}

export default function Swap() {
  const [kind, setKind] = useState("first");
  const [names, setNames] = useState(["a", "b", "c"]);
  return (
    <div className="swap">
      <button className="flip" onClick={() => setKind(kind === "first" ? "second" : "first")}>
        flip
      </button>
      <div className="rows">
        <Rows kind={kind} />
      </div>
      <button className="reverse" onClick={() => setNames([...names].reverse())}>
        reverse
      </button>
      <div className="list">
        {names.map((name) => (
          <Counted key={name} name={name} />
        ))}
      </div>
    </div>
  );
}
