import { useState } from "react";

import { ContactHours } from "@src/ui/ContactHours";
import { OrderNumber } from "@src/ui/order";
import styles from "./help.module.css";

export function OrderHelp({ orderId }: { orderId: bigint | number }) {
  const [open, setOpen] = useState(false);
  const [asked, setAsked] = useState(0);
  return (
    <OrderNumber.Provider value={String(orderId)}>
      <section className={styles.help}>
        <h2>Need help with this order?</h2>
        <p>Quote order #{String(orderId)} when you write to us.</p>
        <button
          className="btn"
          onClick={() => {
            if (!open) setAsked(asked + 1);
            setOpen(!open);
          }}
        >
          {open ? "Hide contact options" : "Show contact options"}
        </button>
        {open ? (
          <ul className={styles.options}>
            <li>
              <a href="mailto:help@snapfire.shop">help@snapfire.shop</a>
            </li>
            <ContactHours />
          </ul>
        ) : null}
        {asked > 1 ? <p className="asked-often">Opened {asked} times. Chat is the fastest way to reach us.</p> : null}
      </section>
    </OrderNumber.Provider>
  );
}
