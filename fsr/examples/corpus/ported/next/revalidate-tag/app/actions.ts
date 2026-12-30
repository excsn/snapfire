"use server";
import { revalidateTag } from "next/cache";

export async function again() {
  revalidateTag("books", "max");
}
