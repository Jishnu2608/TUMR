import { initial, press } from "./calculator.js";

let state = initial();
const result = document.getElementById("result");
const pending = document.getElementById("pending");

function render() {
  result.textContent = state.display;
  pending.textContent = state.op ? `${state.stored} ${state.op}` : "";
}

document.getElementById("keys").addEventListener("click", (e) => {
  const key = e.target.closest("button")?.dataset.k;
  if (!key) return;
  state = press(state, key);
  render();
});

render();
