import { useState } from "react";

export default function AttributesServer() {
  const [toggles, setToggles] = useState(0);
  return (
    <div>
      <button id="server-button" type="button" popoverTarget="server-menu">
        menu
      </button>
      <div id="server-menu" popover="auto" onToggle={() => setToggles(toggles + 1)}>
        menu
      </div>
      <output id="server-toggles">{toggles}</output>
    </div>
  );
}
