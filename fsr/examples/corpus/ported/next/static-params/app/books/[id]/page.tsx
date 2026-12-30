import { allBooks, oneBook } from "@/lib/db";
import type { Metadata } from "next";

type Props = { params: Promise<{ id: string }> };

export async function generateStaticParams() {
  const books = await allBooks();
  return books.map((b) => ({ id: String(b.id) }));
}

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { id } = await params;
  const book = await oneBook(Number(id));
  return { title: book?.title };
}

export default async function BookPage({ params }: Props) {
  const { id } = await params;
  const book = await oneBook(Number(id));
  return <h1>{book?.title}</h1>;
}
