import type { Ctx } from "@snapfire/fsr/host";
import { modified } from "@snapfire/fsr/head";
import { notices } from "@src/content";

export async function load({ params }: Ctx<"/notice/{id}">) {
  const notice = notices.find((n) => n.id === params.id) ?? null;
  if (notice === null) {
    return { notice, body: null };
  }
  const grouped = notice.body.replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const body = grouped.replace(/(["'])(.+?)\1/g, "\u201c$2\u201d");
  return { notice, body };
}

export const meta = ({ data }: { data: { notice: { title: string; posted: string } | null } }) => ({
  title: data.notice ? data.notice.title : "No such notice",
  head: data.notice ? [modified(data.notice.posted)] : [],
});

export const paths = () => notices.map((n) => ({ id: n.id }));
