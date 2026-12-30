import type { GetStaticPaths, GetStaticProps } from "next";
import { useRouter } from "next/router";
import { allBooks, oneBook, type Book } from "@/lib/db";

export const getStaticPaths: GetStaticPaths = async () => {
  const books = await allBooks();
  return { paths: books.map((b) => ({ params: { id: String(b.id) } })), fallback: false };
};

export const getStaticProps = (async ({ params }) => {
  const book = await oneBook(Number(params?.id));
  if (!book) return { notFound: true };
  return { props: { book }, revalidate: 60 };
}) satisfies GetStaticProps<{ book: Book }>;

export default function BookPage({ book }: { book: Book }) {
  const router = useRouter();
  return <h1>{book.title} {router.query.id}</h1>;
}
