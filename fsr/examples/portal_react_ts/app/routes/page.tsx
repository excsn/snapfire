import type { RootProps } from "@generated/client";
import { Link } from "@snapfire/fsr/components";

export default function IndexPage({ teams, visits, apps }: RootProps) {
  return (
    <div>
      <h1>Teams</h1>
      <p className="mb-5 text-ink-soft">Each team owns the site under its path and deploys it on its own schedule. This is your visit number {Number(visits)} in this session.</p>
      <ul className="grid gap-3">
        {teams.map((team) => (
          <li key={team.name} className="flex items-baseline gap-4 rounded-[10px] border border-line bg-card px-[18px] py-3.5">
            <Link href={team.site}>{team.name}</Link>
            <span className="text-[13px] text-ink-soft">lead {team.lead}</span>
            <code className="ml-auto">{team.site}</code>
          </li>
        ))}
      </ul>
      {apps.length > 0 ? (
        <section className="mt-6">
          <h2>Apps</h2>
          <ul className="grid gap-3">
            {apps.map((app) => (
              <li key={app.at} className="flex items-baseline gap-4">
                <span>{app.name}</span>
                <install manifest={app.manifest}>
                  <Link href={app.root}>Open {app.name}</Link>
                </install>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </div>
  );
}
