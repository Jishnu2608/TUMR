// Calculator rules (the same behaviour as the app samples).
export function initial() {
  return { display: "0", stored: null, op: null, fresh: false };
}

const apply = (a, op, b) =>
  op === "+" ? a + b : op === "−" ? a - b : op === "×" ? a * b : b === 0 ? NaN : a / b;

const show = (n) => (Number.isFinite(n) ? String(Number(n.toPrecision(12))) : "Error");

export function press(s, k) {
  if (s.display === "Error" && k !== "AC") s = initial();
  if (/^[0-9]$/.test(k)) {
    const d = s.fresh || s.display === "0" ? k : s.display + k;
    return { ...s, display: d, fresh: false };
  }
  switch (k) {
    case ".":
      if (s.fresh) return { ...s, display: "0.", fresh: false };
      return s.display.includes(".") ? s : { ...s, display: s.display + "." };
    case "AC":
      return initial();
    case "⌫":
      return { ...s, display: s.display.length > 1 ? s.display.slice(0, -1) : "0" };
    case "±":
      return { ...s, display: show(-Number(s.display)) };
    case "%":
      return { ...s, display: show(Number(s.display) / 100) };
    case "=":
      if (s.op === null) return s;
      return { display: show(apply(s.stored, s.op, Number(s.display))), stored: null, op: null, fresh: true };
    default: {
      const value = s.op !== null && !s.fresh ? apply(s.stored, s.op, Number(s.display)) : Number(s.display);
      return { display: show(value), stored: value, op: k, fresh: true };
    }
  }
}
