import { content } from "@snapfire/fsr/host";
import type { Ctx } from "@snapfire/fsr/host";

export async function load({ services, session }: Ctx) {
  session.visits = session.visits + 1;
  const teams = await services.directory.listTeams();
  return { teams, visits: session.visits, apps: content.installable() };
}

export const meta = () => ({ title: "Acme portal" });
