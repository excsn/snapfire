export default function Tally({ tally }: { tally: { words: number; seconds: number } }) {
  return (
    <aside className="tally" id="tally" data-words={tally.words}>
      The backend had pushed {tally.words} words when this page was asked for. It took {tally.seconds} seconds to count them. The rest of the page did not wait.
    </aside>
  );
}
