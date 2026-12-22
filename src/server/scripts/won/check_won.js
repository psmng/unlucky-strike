// Check the amounts static/js/won-hint.js reads out.
// Run from src/server:  node scripts/won/check_won.js
require("../../static/js/won-hint.js");

const CASES = [
  ["", ""], ["abc", ""], ["-50000", ""], ["0", ""], ["9999", ""], ["1e16", ""],
  ["10000", "1만 원"],
  ["10320", "1만 320원"],
  ["2500000", "250만 원"],
  ["12345678", "1,234만 5,678원"],
  ["100000000", "1억 원"],
  ["100000001", "1억 1원"],
  ["350000000", "3억 5,000만 원"],
  ["99999999.6", "1억 원"],
  ["1200000000000", "1조 2,000억 원"],
  ["1000000010000", "1조 1만 원"],
];

const failed = CASES.filter(([input, want]) => globalThis.wonText(input) !== want);
failed.forEach(([input, want]) => console.error(`${input}: got "${globalThis.wonText(input)}", want "${want}"`));
if (failed.length) process.exit(1);
console.log(`${CASES.length} amounts OK`);
