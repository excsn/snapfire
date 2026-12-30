import { NextResponse } from "next/server";
import { oneBook } from "@/lib/db";

export async function GET(_request: Request, { params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const book = await oneBook(Number(id));
  if (!book) return NextResponse.json({ error: "Not found" }, { status: 404 });
  return Response.json(book);
}
