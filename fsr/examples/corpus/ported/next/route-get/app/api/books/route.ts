import { NextResponse } from "next/server";
import type { NextRequest } from "next/server";
import { allBooks } from "@/lib/db";

export async function GET(request: NextRequest) {
  const q = request.nextUrl.searchParams.get("q") ?? "";
  const books = await allBooks();
  return NextResponse.json(books.filter((b) => b.title.includes(q)));
}

export async function POST(request: NextRequest) {
  const body = await request.json();
  return NextResponse.json({ title: body.title }, { status: 201 });
}
