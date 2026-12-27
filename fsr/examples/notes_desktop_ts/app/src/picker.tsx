import { useEffect, useState } from "react";
import { navigate } from "@snapfire/fsr/client";
import { onOpenFiles, openExternal, openFile, share } from "@snapfire/fsr/desktop";

export function Picker({ note }: { note: string }) {
  const [said, setSaid] = useState("");
  useEffect(() => onOpenFiles((paths) => navigate(`/?path=${encodeURIComponent(paths[0])}`)), []);
  const pick = async () => {
    try {
      const paths = await openFile({ filters: [{ name: "Notes", extensions: ["md", "txt"] }] });
      if (paths) navigate(`/?path=${encodeURIComponent(paths[0])}`);
    } catch (e) {
      setSaid((e as Error).message);
    }
  };
  const docs = async () => {
    try {
      await openExternal("https://github.com/vadimdemedes/ink");
    } catch (e) {
      setSaid((e as Error).message);
    }
  };
  const send = async () => {
    try {
      setSaid((await share([note])) ? "" : "Nothing was chosen to share it with.");
    } catch (e) {
      setSaid((e as Error).message);
    }
  };
  return (
    <div className="picker">
      <button type="button" onClick={pick}>Open a note…</button>
      <button type="button" onClick={docs}>Open a link in the browser</button>
      {note !== "" && <button type="button" id="share" onClick={send}>Share this note…</button>}
      {said && <p className="said">{said}</p>}
    </div>
  );
}
