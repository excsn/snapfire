import { useState } from "react";

export default function Ordinal() {
  const [n, setN] = useState(1);
  const hour = new Date(Date.UTC(2025, 0, 1, 15 + n - 1));
  return (
    <button className="ordinal" onClick={() => setN(n + 1)}>
      <span className="nth">{n}</span> <span className="form">{new Intl.PluralRules("es-ES", { type: "ordinal" }).select(n)}</span> <span className="time">{hour.toLocaleTimeString("en-IN", { timeZone: "UTC" })}</span> <span className="day">{new Intl.DateTimeFormat("ko", { year: "numeric", month: "numeric", day: "numeric", hour: "numeric", timeZone: "UTC" }).format(hour)}</span>
    </button>
  );
}
