import { Island } from "@snapfire/fsr/components";

import Attributes from "@src/ui/Attributes";
import AttributesVue from "@src/ui/AttributesVue.vue";

const FILE = "/pictures/fsr-attributes-check.txt";

export default function AttributesPage() {
  return (
    <section>
      <a id="plain-bare" href={FILE} download>
        bare
      </a>
      <Island when="load">
        <Attributes on={true} off={false} file={FILE} />
      </Island>
      <Island when="load">
        <AttributesVue on={true} off={false} file={FILE} />
      </Island>
    </section>
  );
}
