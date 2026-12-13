import type { Ctx } from "@snapfire/fsr/host";
import { notices } from "@src/content";

export async function load({ query }: Ctx<"/">) {
  const q = (query.q ?? "").trim();
  if (q === "") {
    return { q, found: notices };
  }
  const word = new RegExp(`\\b${q.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`, "i");
  const found = notices.filter((n) => word.test(n.title) || word.test(n.body));
  return { q, found };
}

export const meta = () => ({ title: "Noticeboard", description: "What is on the board this week." });
