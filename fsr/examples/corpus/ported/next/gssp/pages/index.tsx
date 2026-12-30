import type { GetServerSideProps, InferGetServerSidePropsType } from "next";
import Head from "next/head";
import { allBooks, type Book } from "@/lib/db";

export const getServerSideProps: GetServerSideProps<{ books: Book[] }> = async () => {
  const books = await allBooks();
  return { props: { books } };
};

export default function Home({ books }: InferGetServerSidePropsType<typeof getServerSideProps>) {
  return <><Head><title>Books</title></Head><ul>{books.map((b) => <li key={b.id}>{b.title}</li>)}</ul></>;
}
