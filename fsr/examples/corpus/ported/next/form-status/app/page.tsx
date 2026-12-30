import { save } from "./actions";
import { Submit } from "./submit";

export default function Home() {
  return <form action={save}><input name="name" /><Submit /></form>;
}
