interface State {
  count: number;
}

const state: State = { count: 0 };
const app = document.querySelector<HTMLElement>("#app")!;

function button(label: string, onClick: () => void): void {
  const b = document.createElement("button");
  b.textContent = label;
  b.style.cssText = "display:block;margin:12px 0;padding:12px;font-size:20px";
  b.onclick = onClick;
  app.append(b);
}

const title = document.createElement("h1");
title.textContent = "Vite edit 20";
const count = document.createElement("p");
count.textContent = "Count: 0";
app.append(title, count);
localStorage.setItem("owner", "web-vite");

button("Add one", () => {
  state.count += 1;
  count.textContent = `Count: ${state.count}`;
});
button("Throw error", () => {
  throw new Error("POC-02 web error on purpose");
});
console.log(`shown ${title.textContent}`);
