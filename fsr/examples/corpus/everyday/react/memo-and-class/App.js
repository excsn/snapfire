import { Component, Fragment, forwardRef, memo, useMemo, useReducer } from "react";

const Square = memo(function Square({ n }) {
  return <b>{n}</b>;
});

const Label = forwardRef(function Label({ text }, ref) {
  return <i ref={ref}>{text}</i>;
});

class Counter extends Component {
  state = { n: 3 };
  render() {
    return <button onClick={() => this.setState({ n: this.state.n + 1 })}>{this.state.n}</button>;
  }
}

export default function App() {
  const [n, add] = useReducer((n, by) => n + by, 4);
  const square = useMemo(() => n * n, [n]);
  return (
    <>
      <Square n={square} />
      <Label text="z" />
      {[1, 2].map((k) => (
        <Fragment key={k}>{k},</Fragment>
      ))}
      <button onClick={() => add(1)}>+</button>
      <Counter />
    </>
  );
}
