import styles from "./card.module.css";
import * as all from "./card.module.css";
import { title } from "./card.module.css";

export function card(): string {
  return [styles.badge, styles.lead, styles["my-note"], all.title, title].join(" ");
}
