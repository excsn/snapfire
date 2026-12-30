import { allBooks, oneBook } from "@/lib/db";

export default async function Home() {
  const [books, first] = await Promise.all([allBooks(), oneBook(1)]);
  return <p>{books.length} {first?.title}</p>;
}
