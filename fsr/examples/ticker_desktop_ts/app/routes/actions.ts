import { action, fail } from "@snapfire/fsr/host";
import type { ActionCtx } from "@snapfire/fsr/host";
import type { SaveInput } from "@schemas/inputs";

export const save = action(async ({ input, native }: ActionCtx<SaveInput>) => {
  const saved = await native.ticker.save({ path: input.path });
  if (saved.error) fail("invalid", saved.error);
  return { path: saved.path, words: saved.words };
});
