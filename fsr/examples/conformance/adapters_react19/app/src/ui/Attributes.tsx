import { useState } from "react";

export default function Attributes({ on, off, file }: { on: boolean; off: boolean; file: string }) {
  const [toggles, setToggles] = useState(0);
  const [menu, setMenu] = useState("closed");
  return (
    <div>
      <a id="react-bare" href={file} download>
        bare
      </a>
      <a id="react-bound" href={file} download={on}>
        bound
      </a>
      <a id="react-off" href={file} download={off}>
        off
      </a>
      <a id="react-named" href={file} download="fsr-attributes-named.txt">
        named
      </a>
      <button id="react-button" type="button" popoverTarget="react-menu">
        menu
      </button>
      <div
        id="react-menu"
        popover="auto"
        onToggle={(event) => {
          setToggles((count) => count + 1);
          setMenu(event.newState);
        }}
      >
        menu
      </div>
      <output id="react-toggles">{toggles}</output>
      <output id="react-state">{menu}</output>
    </div>
  );
}
