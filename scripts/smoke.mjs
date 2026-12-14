// AgSnapTool 스모크 테스트. 사용: node scripts/smoke.mjs [--build] [--keep]
//
// release exe를 임시 폴더로 격리해서 실행한다(LOCALAPPDATA/TEMP를 바꾸므로
// 실제 캡처와 설정은 건드리지 않는다). WebView2 디버그 포트(CDP)로 갤러리를
// 조작해 시나리오를 확인한다. 캡처 훅은 다루지 않는다(수동 테스트).
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const exe = path.join(root, "target", "release", "agsnaptool.exe");
const PORT = 9333;
const CLEAN_MS = 1500;
const args = new Set(process.argv.slice(2));

const results = [];
function check(name, ok, detail = "") {
  results.push({ name, ok });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${ok ? "" : detail ? ` — ${detail}` : ""}`);
}
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function until(label, probe, timeoutMs = 15000) {
  const end = Date.now() + timeoutMs;
  for (;;) {
    const value = await probe();
    if (value) return value;
    if (Date.now() > end) throw new Error(`시간 초과: ${label}`);
    await sleep(150);
  }
}

// ---- 테스트 데이터 ----
function crc32(buffer) {
  let crc = ~0;
  for (const byte of buffer) {
    crc ^= byte;
    for (let k = 0; k < 8; k++) crc = (crc >>> 1) ^ (0xedb88320 & -(crc & 1));
  }
  return ~crc >>> 0;
}
function chunk(type, data) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(data.length, 0);
  head.write(type, 4, "ascii");
  const tail = Buffer.alloc(4);
  tail.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])), 0);
  return Buffer.concat([head, data, tail]);
}
function png(width, height, [r, g, b]) {
  const row = Buffer.concat([Buffer.from([0]), Buffer.from(Array(width).fill([r, g, b]).flat())]);
  const raw = Buffer.concat(Array(height).fill(row));
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", zlib.deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
const pad = (n) => String(n).padStart(2, "0");
function dayText(daysAgo) {
  const date = new Date();
  date.setDate(date.getDate() - daysAgo);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}
function seedShot(shotsDir, daysAgo, time, color) {
  const day = dayText(daysAgo);
  const folder = path.join(shotsDir, day);
  fs.mkdirSync(folder, { recursive: true });
  const name = `Screenshot-${day.replaceAll("-", "")}-${time}.png`;
  fs.writeFileSync(path.join(folder, name), png(320, 200, color));
  return { key: `${day}/${name}`, file: path.join(folder, name) };
}

// ---- CDP ----
let socket;
let exited = null;
let nextId = 1;
const waiting = new Map();
async function connect() {
  const target = await until("WebView2 디버그 포트", async () => {
    if (exited !== null) throw new Error(`앱이 먼저 종료됨 (exit ${exited})`);
    try {
      const list = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
      return list.find((item) => item.type === "page" && item.webSocketDebuggerUrl);
    } catch {
      return null;
    }
  });
  socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = () => reject(new Error("CDP 연결 실패"));
  });
  socket.onmessage = (event) => {
    const message = JSON.parse(event.data);
    const pending = waiting.get(message.id);
    if (pending) {
      waiting.delete(message.id);
      message.error ? pending.reject(new Error(message.error.message)) : pending.resolve(message.result);
    }
  };
}
function cdp(method, params = {}) {
  const id = nextId++;
  socket.send(JSON.stringify({ id, method, params }));
  return new Promise((resolve, reject) => waiting.set(id, { resolve, reject }));
}
async function js(expression) {
  const out = await cdp("Runtime.evaluate", {
    expression,
    awaitPromise: true,
    returnByValue: true,
  });
  if (out.exceptionDetails) throw new Error(out.exceptionDetails.text + " " + (out.exceptionDetails.exception?.description ?? ""));
  return out.result.value;
}
async function mouse(type, x, y, clickCount = 0) {
  await cdp("Input.dispatchMouseEvent", { type, x, y, button: "left", buttons: type === "mouseReleased" ? 0 : 1, clickCount });
}
async function click(x, y, count = 1) {
  await mouse("mouseMoved", x, y);
  for (let i = 1; i <= count; i++) {
    await mouse("mousePressed", x, y, i);
    await mouse("mouseReleased", x, y, i);
  }
}
async function pressEscape() {
  const key = { key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 };
  await cdp("Input.dispatchKeyEvent", { type: "keyDown", ...key });
  await cdp("Input.dispatchKeyEvent", { type: "keyUp", ...key });
}
const cards = () =>
  js(`[...document.querySelectorAll('.card')].map(c => { const i = c.querySelector('img'); return { broken: !(i && i.complete && i.naturalWidth > 0) }; })`);

// ---- 실행 ----
if (args.has("--build")) {
  console.log("cargo build --release ...");
  const built = spawnSync("cargo.exe", ["build", "--release"], { cwd: root, stdio: "inherit" });
  if (built.status !== 0) process.exit(built.status ?? 1);
}
if (!fs.existsSync(exe)) {
  console.error(`release exe가 없다: ${exe}\n먼저 cargo build --release 하거나 --build를 붙여라.`);
  process.exit(2);
}

const sandbox = fs.mkdtempSync(path.join(os.tmpdir(), "agsnap-smoke-"));
const localApp = path.join(sandbox, "local");
const tempDir = path.join(sandbox, "temp");
const dataDir = path.join(localApp, "AgSnapTool");
const shotsDir = path.join(dataDir, "shots");
fs.mkdirSync(tempDir, { recursive: true });
fs.mkdirSync(shotsDir, { recursive: true });

// 보관 7일로 시작한다. 3일 전 캡처는 아직 지워지지 않아 갤러리에 뜬다.
fs.writeFileSync(path.join(dataDir, "settings.json"), JSON.stringify({ delete_old: true, retention_days: 7, language: "ko" }));
const stale = seedShot(shotsDir, 3, "090000", [200, 60, 60]);
const lockedOld = seedShot(shotsDir, 3, "090100", [60, 60, 200]);
const recent = seedShot(shotsDir, 0, "090000", [60, 160, 60]);
fs.writeFileSync(path.join(dataDir, "notes.json"), JSON.stringify({ [lockedOld.key]: { locked: true } }));

console.log(`격리 폴더: ${sandbox}`);
const app = spawn(exe, [], {
  env: {
    ...process.env,
    AGSNAP_TEST: "1",
    AGSNAP_CLEAN_INTERVAL_MS: String(CLEAN_MS),
    LOCALAPPDATA: localApp,
    TEMP: tempDir,
    TMP: tempDir,
    // Tauri는 WebView 데이터를 실제 LOCALAPPDATA 폴더에 만들므로 따로 지정한다.
    WEBVIEW2_USER_DATA_FOLDER: path.join(sandbox, "webview"),
    AGSNAP_DEBUG_PORT: String(PORT),
  },
  stdio: "ignore",
});

app.on("exit", (code) => {
  exited = code;
});
try {
  await connect();
  await cdp("Runtime.enable");
  await until("갤러리 카드 3장", async () => (await cards()).length === 3);

  // 시나리오 1: 지난 캡처 삭제 뒤 갤러리가 갱신된다 (2.7.21)
  let startup = [];
  try {
    startup = await until("이미지 로드", async () => {
      const list = await cards();
      return list.every((c) => !c.broken) ? list : null;
    }, 5000);
  } catch {
    startup = await cards();
  }
  check("시작: 카드 3장, 깨진 이미지 없음", startup.length === 3 && startup.every((c) => !c.broken));
  await js(`window.__TAURI__.core.invoke('set_retention_days', { days: 1 })`);
  await until("지난 캡처 삭제 반영", async () => !fs.existsSync(stale.file), CLEAN_MS * 4 + 3000);
  check("1. 오래된 캡처 파일이 지워진다", !fs.existsSync(stale.file));
  check("1. 잠긴 오래된 캡처는 남는다", fs.existsSync(lockedOld.file));
  check("1. 최근 캡처는 남는다", fs.existsSync(recent.file));
  let after;
  try {
    after = await until("갤러리 갱신", async () => {
      const list = await cards();
      return list.length === 2 ? list : null;
    }, 5000);
  } catch {
    after = await cards();
  }
  check("1. 갤러리가 새로고침되어 카드 2장", after.length === 2, `카드 ${after.length}장`);
  check("1. 깨진 이미지가 없다", after.every((c) => !c.broken));

  // 시나리오 2: 돋보기는 클릭으로 닫히지 않고 Esc로 닫힌다 (2.7.20)
  const rect = await js(`(() => { const r = document.querySelector('.card').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`);
  await click(rect.x, rect.y, 2);
  await until("돋보기 열림", () => js(`!document.querySelector('#lens').hidden`), 5000);
  await until("돋보기 이미지 로드", () => js(`document.querySelector('#lens-image').naturalWidth > 0`), 5000);
  check("2. 더블클릭으로 돋보기가 열린다", await js(`!document.querySelector('#lens').hidden`));
  const view = await js(`(() => { const r = document.querySelector('#lens-image').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2, w: innerWidth, h: innerHeight, left: r.x }; })()`);
  await click(view.x, view.y);
  await sleep(300);
  check("2. 이미지를 클릭해도 닫히지 않는다", await js(`!document.querySelector('#lens').hidden`));
  await click(6, view.h - 6);
  await sleep(300);
  check("2. 이미지 밖을 클릭해도 닫히지 않는다", await js(`!document.querySelector('#lens').hidden`));
  await pressEscape();
  await sleep(300);
  check("2. Esc로 닫힌다", await js(`document.querySelector('#lens').hidden`));
} catch (failure) {
  check("스모크 실행 중 오류 없음", false, String(failure.message ?? failure));
} finally {
  try {
    socket?.close();
  } catch {}
  spawnSync("taskkill", ["/PID", String(app.pid), "/T", "/F"], { stdio: "ignore" });
  // 격리 폴더를 쓰는 WebView2 프로세스가 남지 않게 정리한다.
  const leftover = `Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -like '*${path.basename(sandbox)}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  spawnSync("powershell", ["-NoProfile", "-Command", leftover], { stdio: "ignore" });
  await sleep(800);
  if (!args.has("--keep")) {
    try {
      fs.rmSync(sandbox, { recursive: true, force: true });
    } catch {}
  }
}

const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length - failed}/${results.length} 통과`);
process.exit(failed ? 1 : 0);
