"use server";

export async function save(formData: FormData) {
  console.log(formData.get("name"));
}
