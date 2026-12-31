import { useState } from "react";

export default function Attributes({ on, off, file }: { on: boolean; off: boolean; file: string }) {
  const [clicks, setClicks] = useState(0);
  return (
    <div>
      <a id="react-bare" href={file} download onClick={() => setClicks(clicks + 1)}>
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
      <output id="react-clicks">{clicks}</output>
    </div>
  );
}
