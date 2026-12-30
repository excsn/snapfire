"use server";
import { cookies } from "next/headers";
import { redirect } from "next/navigation";

export async function setTheme(formData: FormData) {
  const jar = await cookies();
  jar.set("theme", String(formData.get("theme")), { path: "/", maxAge: 3600 });
  redirect("/");
}
