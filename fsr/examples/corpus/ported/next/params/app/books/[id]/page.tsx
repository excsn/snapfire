import { notFound } from "next/navigation";
import { oneBook } from "@/lib/db";

export default async function BookPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const book = await oneBook(Number(id));
  if (!book) notFound();
  return <h1>{book.title}</h1>;
}
