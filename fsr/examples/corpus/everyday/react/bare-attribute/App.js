function Flag({ on = false }) {
  return <b>{on ? "open" : "shut"}</b>;
}

export default function App() {
  return <Flag on />;
}
