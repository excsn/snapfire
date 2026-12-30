"use server";
import { revalidatePath } from "next/cache";

const names: string[] = [];

export async function addName(formData: FormData) {
  const name = formData.get("name") as string;
  names.push(name);
  revalidatePath("/");
}
