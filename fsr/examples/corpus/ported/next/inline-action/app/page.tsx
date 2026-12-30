import { redirect } from "next/navigation";

export default function Home() {
  async function create(formData: FormData) {
    "use server";
    const title = formData.get("title") as string;
    console.log(title);
    redirect("/");
  }
  return <form action={create}><input name="title" /><button>Create</button></form>;
}
