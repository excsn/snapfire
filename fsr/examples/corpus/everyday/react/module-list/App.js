let next = 0;
const items = [];
for (let i = 0; i < 3; i++) {
  items.push({ id: next++, name: "Item " + i });
}

export default function App() {
  return (
    <ul>
      {items.map((item) => (
        <li key={item.id}>{item.name}</li>
      ))}
    </ul>
  );
}
