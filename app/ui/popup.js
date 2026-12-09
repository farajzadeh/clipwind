// Clipwind popup: draws the rolling wheel and the search list.
// The Rust side sends "render", "search" and "hide" events.
const { listen } = window.__TAURI__.event;
const { invoke } = window.__TAURI__.core;

const $ = (id) => document.getElementById(id);
const card = $("card");
const drum = $("drum");
const query = $("query");
const results = $("results");

const ROW = 34;          // must match --row
const SPAN = 2.6;        // rows from the centre to the edge of the wheel
const DURATION = 190;    // ms per step
const SLOTS = [-3, -2, -1, 0, 1, 2, 3];

// One element per slot; rows are positioned every frame from the roll offset
const rows = SLOTS.map((offset) => {
  const el = document.createElement("div");
  el.className = "drow";
  drum.appendChild(el);
  return { offset, el };
});

let view = null;
let mode = "hidden";     // hidden | cycle | search
let roll = 0;            // current offset in px (animates towards 0)
let anim = null;         // {from, start, duration}
let lastStep = 0;

const ease = (t) => 1 - Math.pow(1 - t, 3);

// Depth on a cylinder: rows shrink and fade toward the top and bottom
function depth(pos) {
  const d = Math.min(Math.abs(pos) / (ROW * SPAN), 1);
  return { scale: 1 - 0.22 * d * d, opacity: Math.max(0, 1 - d * 1.05) };
}

function layout() {
  for (const { offset, el } of rows) {
    const pos = offset * ROW + roll;
    const { scale, opacity } = depth(pos);
    el.style.transform = `translateY(${pos}px) scale(${scale})`;
    el.style.opacity = el.textContent ? opacity : 0;
  }
}

function frame(now) {
  if (!anim) return;
  const t = Math.min((now - anim.start) / anim.duration, 1);
  roll = anim.from * (1 - ease(t));
  layout();
  if (t < 1) requestAnimationFrame(frame);
  else anim = null;
}

function startRoll(delta) {
  if (!view.animation || delta === 0) {
    roll = 0;
    anim = null;
    layout();
    return;
  }
  // Holding the key repeats faster than one roll: carry on from where the
  // wheel is, never more than one row behind, and shorten the roll to keep up
  const now = performance.now();
  const since = now - lastStep;
  lastStep = now;
  const duration = since < DURATION ? Math.max(since, 50) : DURATION;
  roll = Math.max(-ROW, Math.min(ROW, roll + delta * ROW));
  anim = { from: roll, start: now, duration };
  layout();
  requestAnimationFrame(frame);
}

function hint(v) {
  if (!v.showHints) return "";
  const release = v.releasePastes ? "release to paste" : "Enter to paste";
  return `V / → next · ← back · S search · Esc cancel · ${release}`;
}

function fit() {
  const h = Math.ceil(card.getBoundingClientRect().height) + 16;
  invoke("resize", { height: h });
}

function showCycle(v) {
  view = v;
  $("counter").textContent = `${v.index + 1} / ${v.total}`;
  $("meta").textContent = v.meta;
  $("hint").textContent = hint(v);
  $("hint").classList.toggle("hidden", !v.showHints);
  for (const r of rows) {
    const data = v.rows.find((x) => x.offset === r.offset);
    r.el.textContent = data && data.text ? data.text : "";
    r.el.classList.toggle("current", r.offset === 0);
  }
  if (mode !== "cycle") {
    mode = "cycle";
    $("search").classList.add("hidden");
    drum.classList.remove("hidden");
    card.classList.remove("hidden");
    roll = 0;
    anim = null;
    layout();
    fit();
  } else {
    startRoll(v.delta);
  }
}

// ── Search ──────────────────────────────────────────────────────────────────
let hits = [];
let selected = 0;
let searchSeq = 0;

function escapeHtml(s) {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

// Bold every occurrence of every search word
function highlight(text, q) {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return escapeHtml(text);
  const lower = text.toLowerCase();
  const marks = new Array(text.length).fill(false);
  for (const w of words) {
    let i = lower.indexOf(w);
    while (i !== -1) {
      for (let k = i; k < i + w.length; k++) marks[k] = true;
      i = lower.indexOf(w, i + w.length);
    }
  }
  let out = "";
  let open = false;
  for (let i = 0; i < text.length; i++) {
    if (marks[i] !== open) {
      out += marks[i] ? "<b>" : "</b>";
      open = marks[i];
    }
    out += escapeHtml(text[i]);
  }
  return open ? out + "</b>" : out;
}

function drawResults() {
  results.innerHTML = "";
  const visible = 7;
  const first = Math.max(0, Math.min(selected - 3, hits.length - visible));
  hits.slice(first, first + visible).forEach((h, i) => {
    const li = document.createElement("li");
    li.innerHTML = highlight(h.text, query.value);
    if (first + i === selected) li.className = "selected";
    li.onmousedown = (e) => {
      e.preventDefault();
      invoke("pick", { index: h.index });
    };
    results.appendChild(li);
  });
  $("empty").classList.toggle("hidden", hits.length > 0);
  $("counter").textContent = hits.length ? `${selected + 1} / ${hits.length}` : "0 results";
  $("meta").textContent = "search";
  fit();
}

async function runSearch() {
  const seq = ++searchSeq;
  const found = await invoke("search", { query: query.value });
  if (seq !== searchSeq) return; // a newer search already ran
  hits = found;
  selected = 0;
  drawResults();
}

function enterSearch() {
  mode = "search";
  drum.classList.add("hidden");
  $("search").classList.remove("hidden");
  $("hint").textContent = "↑ ↓ select · Enter paste · Esc clear / close";
  card.classList.remove("hidden");
  query.value = "";
  runSearch();
  // Focus once the window has keyboard focus
  setTimeout(() => query.focus(), 30);
}

query.addEventListener("input", runSearch);

document.addEventListener("keydown", (e) => {
  if (mode !== "search") return;
  const page = 7;
  switch (e.key) {
    case "ArrowDown":
    case "Tab":
      selected = Math.min(selected + 1, hits.length - 1);
      break;
    case "ArrowUp":
      selected = Math.max(selected - 1, 0);
      break;
    case "PageDown":
      selected = Math.min(selected + page, hits.length - 1);
      break;
    case "PageUp":
      selected = Math.max(selected - page, 0);
      break;
    case "Enter":
      if (hits[selected]) invoke("pick", { index: hits[selected].index });
      e.preventDefault();
      return;
    case "Escape":
      if (query.value) {
        query.value = "";
        runSearch();
      } else {
        invoke("cancel");
      }
      e.preventDefault();
      return;
    default:
      return;
  }
  e.preventDefault();
  drawResults();
});

// ── Events from Rust ────────────────────────────────────────────────────────
listen("render", (e) => showCycle(e.payload));
listen("search", () => enterSearch());
listen("hide", () => {
  mode = "hidden";
  card.classList.add("hidden");
  anim = null;
});
