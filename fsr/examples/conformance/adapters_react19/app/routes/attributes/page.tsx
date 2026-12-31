import { Island } from "@snapfire/fsr/components";

import Attributes from "@src/ui/Attributes";
import AttributesServer from "@src/ui/AttributesServer";
import AttributesVue from "@src/ui/AttributesVue.vue";

const FILE = "/pictures/fsr-attributes-check.txt";

export default function AttributesPage() {
  return (
    <section>
      <a id="plain-bare" href={FILE} download>
        bare
      </a>
      <button id="plain-button" type="button" popoverTarget="plain-menu">
        menu
      </button>
      <div id="plain-menu" popover="auto">
        menu
      </div>
      <Island when="load">
        <Attributes on={true} off={false} file={FILE} />
      </Island>
      <Island when="load" mode="server">
        <AttributesServer />
      </Island>
      <Island when="load">
        <AttributesVue on={true} off={false} file={FILE} />
      </Island>
    </section>
  );
}
