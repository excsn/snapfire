import { catalog, setLocale } from "@snapfire/fsr/client";
import { t } from "@snapfire/fsr/client";
import type { MessageKey } from "@snapfire/fsr/client/i18n";
import { ctx, expect, load, screen, test } from "@snapfire/fsr/client/testing";

function services() {
  return { fleet: { listAgents: () => [], listAlerts: () => [] } };
}

test("t reads the catalog of the document's locale, with plural forms and placeholders", async () => {
  const c = ctx({ session: { watching: {}, density: "comfortable" }, services: services() });
  await load("/fr-FR/help", { ctx: c });
  expect(screen.getByText("Comment ça marche")).toBeTruthy();
  expect(catalog("fr-FR"), "the document embedded the French table").toBeTruthy();
  expect(catalog("fr-FR")?.["header.help"], "the table holds what the header island names").toEqual("Aide");
  expect(catalog("fr-FR")?.["help.title"], "a message only the server writes is not carried").toBeUndefined();
  expect(t("help.title")).toEqual("Comment ça marche");
  expect(t("agents.watching", { count: 1 })).toEqual("1 agent suivi");
  expect(t("agents.watching", { count: 3 })).toEqual("3 agents suivis");
  expect(t("nothing.here" as MessageKey), "a key no catalog has answers as itself").toEqual("nothing.here");

  await load("/help", { ctx: c });
  expect(screen.getByText("How this works")).toBeTruthy();
  expect(t("agents.watching", { count: 1 })).toEqual("watching 1 agent");
  setLocale("fr-FR");
  expect(t("help.title"), "the French table is still held after switching back").toEqual("Comment ça marche");
});
