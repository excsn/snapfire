"use server";

export type State = { message: string };

export async function signUp(previous: State, formData: FormData): Promise<State> {
  const email = formData.get("email");
  if (typeof email !== "string" || !email.includes("@")) return { message: "An email is needed" };
  return { message: `Welcome ${email}` };
}
