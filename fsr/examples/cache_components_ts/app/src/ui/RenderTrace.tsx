import { useEffect, useState } from "react";

interface Span {
  name: string;
  fields?: Record<string, unknown>;
}

/** What the request that served this page did for `module`, read from the trace the host writes at the end of the page. */
export default function RenderTrace({ module }: { module: string }) {
  const [render, setRender] = useState("");
  useEffect(() => {
    const inline = document.getElementById("sf-trace")?.textContent;
    if (!inline) return;
    const spans: Span[] = JSON.parse(inline).spans ?? [];
    const span = spans.find((s) => s.name === "render" && s.fields?.module === module);
    setRender(span === undefined ? "not rendered" : `cache ${String(span.fields?.cache ?? "none")}`);
  }, [module]);
  return <strong className="render-cache">{render === "" ? "reading" : render}</strong>;
}
