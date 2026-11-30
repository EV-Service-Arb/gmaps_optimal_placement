/* Drives the GUI in headless Chromium over CDP. Run: node smoke.js <url> [certain]
 *
 * `certain`: the server was given --spend-real-quota-i-am-human, and the panel's pull is what is driven.
 *
 * Only what is genuinely browser-shaped lives here: the island hydrates, the picker takes a pairing,
 * the overlay paints and its dots attach. The model's own numbers are `cargo t -p
 * gmaps_optimal_placement_core`'s.
 *
 * The pairing is one the work dir and the copy of prod's panel.db hold competitors for, picked by
 * the start of its labels: SMOKE_CATEGORY, SMOKE_LOCATION. A run of it is bought of a conductor played
 * here, on SMOKE_CONDUCTOR_PORT: what the server was given as `--conductor`. */
const { spawn } = require("node:child_process");
const assert = require("node:assert");
const crypto = require("node:crypto");
const fs = require("node:fs");
const http = require("node:http");

const URL_ = process.argv[2];
assert(URL_, "usage: node smoke.js <url> [certain]");
const CERTAIN = process.argv[3] === "certain";
const CATEGORY = process.env.SMOKE_CATEGORY || "Plombier·FR";
const LOCATION = process.env.SMOKE_LOCATION || "clermont-ferrand · Core";
/// Where the conductor played here puts the one business it ever answers with.
const AT = { lat: 45.7833, lng: 3.096 };
const DAY = 86400e3;
const PORT = 9333;

/// `nodes`: where the shown study's lattice stands, once read; a pull is then told of searches from them.
const conductor = { pulls: [], challenge: null, nodes: null };
http.createServer(async (req, res) => {
  const at = new URL(req.url, "http://conductor");
  let body = "";
  for await (const chunk of req) body += chunk;
  const answer = (status, v, headers = {}) => { res.writeHead(status, { "content-type": "application/json", ...headers }); res.end(JSON.stringify(v)); };
  const signedIn = req.headers.authorization === "Bearer smoke";
  switch (req.method + " " + at.pathname.replace(/[0-9a-f]{64}$/, "KEY")) {
    case "POST /mcp/register": return answer(201, { client_id: "smoke-client" });
    case "GET /mcp/authorize": {
      conductor.challenge = at.searchParams.get("code_challenge");
      const back = new URL(at.searchParams.get("redirect_uri"));
      back.search = new URLSearchParams({ code: "smoke-code", state: at.searchParams.get("state") });
      return answer(303, {}, { location: back.href });
    }
    case "POST /mcp/token": {
      const verifier = new URLSearchParams(body).get("code_verifier");
      const held = crypto.createHash("sha256").update(verifier).digest("base64url") === conductor.challenge;
      return held ? answer(200, { access_token: "smoke" }) : answer(400, { error: "invalid_grant" });
    }
    case "GET /api/v1/tokens": return signedIn ? answer(200, { balance: 100000, prices: { "placement.search": 8 }, unshared_premium: 1200 }) : answer(401, { error: "sign in" });
    case "POST /api/v1/placement/pull": {
      if (!signedIn) return answer(401, { error: "sign in" });
      conductor.pulls.push(JSON.parse(body));
      res.writeHead(200, { "content-type": "text/event-stream" });
      res.write(":\n\n");
      if (conductor.nodes) {
        const asked = conductor.nodes.flatMap(at => [at, at]);
        res.write(`event: round\ndata: ${JSON.stringify({ nodes: asked, price: 8 })}\n\n`);
        for (const [i, at] of asked.entries()) {
          await sleep(150);
          res.write(`event: answered\ndata: ${JSON.stringify({ node: at, tokens: 8 * (i + 1) })}\n\n`);
        }
      }
      return res.end("event: pulled\ndata: {}\n\n");
    }
    case "GET /api/queries_cache/gop/KEY": {
      const places = [{ id: "smoke", displayName: { text: "Plomberie de la fumée" }, location: { latitude: AT.lat, longitude: AT.lng }, rating: 4.5, userRatingCount: 10 }];
      // three days old, so an age slider set under that reads it as not reused
      return answer(200, { answer: { places }, fetched_at: new Date(Date.now() - 3 * DAY).toISOString() });
    }
    default: return answer(404, { error: "no such route" });
  }
}).listen(Number(process.env.SMOKE_CONDUCTOR_PORT), "127.0.0.1");

const chrome = spawn("chromium", [
  "--headless=new", "--disable-gpu", "--no-sandbox", "--window-size=1400,900",
  `--remote-debugging-port=${PORT}`, "about:blank",
], { stdio: "ignore" });

const sleep = ms => new Promise(r => setTimeout(r, ms));
// unbuffered: a hang mid-run should still show how far it got
const log = (...a) => fs.writeSync(1, a.map(x => (typeof x === "string" ? x : JSON.stringify(x))).join(" ") + "\n");

async function main() {
  let targets;
  for (let i = 0; i < 40; i++) {
    try { targets = await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json(); break; }
    catch { await sleep(250); }
  }
  const ws = new WebSocket(targets.find(t => t.type === "page").webSocketDebuggerUrl);
  await new Promise(r => ws.addEventListener("open", r));

  let id = 0;
  const pending = new Map();
  const errors = [];
  ws.addEventListener("message", ev => {
    const m = JSON.parse(ev.data);
    if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
    if (m.method === "Runtime.exceptionThrown")
      errors.push(m.params.exceptionDetails.exception?.description || "exception");
  });
  const send = (method, params = {}) => new Promise(res => {
    const i = ++id; pending.set(i, res);
    ws.send(JSON.stringify({ id: i, method, params }));
  });
  const evaluate = async expr => {
    const r = await send("Runtime.evaluate", { expression: expr, returnByValue: true, awaitPromise: true });
    if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception.description);
    return r.result.result.value;
  };
  const until = async (expr, what, tries = 240) => {
    for (let i = 0; i < tries; i++) {
      if (await evaluate(expr).catch(() => false)) return;
      await sleep(500);
    }
    throw new Error(`${what} never happened; banner: ${await evaluate("document.querySelector('#banner')?.innerText ?? null")}`);
  };
  // one uikit `Command` per axis
  const items = n => `[...document.querySelectorAll('#picker [data-slot=command]')[${n}].querySelectorAll('[data-slot=command-item]')]`;
  const pick = (n, start) => evaluate(`(() => { const i = ${items(n)}.find(i => i.textContent.startsWith(${JSON.stringify(start)}));
    if (!i) throw new Error('no row starts with ' + ${JSON.stringify(start)}); i.click(); return i.textContent; })()`);

  const say = (el, v) => evaluate("(e => { e.value = " + JSON.stringify(v) + "; e.dispatchEvent(new Event('input', { bubbles: true })); })(document.querySelector('" + el + "'))");
  // ours are the four the overlay puts in the map's pane, the lattice's last
  const lattice = `(() => { const cv = [...document.querySelectorAll('#map canvas')].filter(c => c.style.pointerEvents === 'none').at(-1);
    const d = cv.getContext('2d').getImageData(0, 0, cv.width, cv.height).data; let n = 0; for (let i = 3; i < d.length; i += 4 * 13) if (d[i] > 0) n++; return n; })()`;
  const ctl = "document.querySelector('#ctl').innerText";

  await send("Runtime.enable");
  await send("Page.enable");
  await send("Page.navigate", { url: URL_ });
  await until("!!document.querySelector('#picker [data-slot=command-input]')", "the picker");
  if (!CERTAIN) {
    // a city, made in the picker and opened on its own: its lattice is drawn before anything is bought
    await pick(1, "+ new area");
    await until("!!document.querySelector('#newArea')", "the new-area form", 20);
    await say("#commune", "clermont");
    const clermont = "[...document.querySelectorAll('#newArea .commune')].find(r => r.textContent.startsWith('Clermont-Ferrand · 63113'))";
    await until("!!" + clermont, "the communes the grid names", 240);
    await evaluate(clermont + ".click()");
    await evaluate("document.querySelector('#makeArea').click()");
    await until("/Sampling grid \\(\\d+ nodes/.test(" + ctl + ")", "the city's lattice", 240);
    await sleep(500);
    assert((await evaluate(lattice)) > 0, "the lattice is painted");
    await send("Input.dispatchKeyEvent", { type: "keyDown", key: "t", text: "t" });
    await until("!!document.querySelector('#picker')", "the picker again", 20);
    log("picked:", await pick(0, CATEGORY), "×", await pick(1, LOCATION));
    await evaluate("document.querySelector('#picker [data-slot=button]').click()");
  } else {
    log("picked:", await pick(0, CATEGORY), "×", await pick(1, LOCATION));
    await evaluate("document.querySelector('#picker [data-slot=button]').click()");
  }
  await until("document.querySelectorAll('#tabs .tab:not(.add)').length === " + (CERTAIN ? 1 : 2) + " && !/building/.test(document.querySelector('#banner')?.innerText ?? '') && document.querySelectorAll('#ctl select option').length > 0 && document.querySelectorAll('#ticks span').length > 0", "the panel and its legend");

  const s = await evaluate(`(() => {
    const cv = document.querySelector('#map canvas');
    return {
      tabs: [...document.querySelectorAll('#tabs .tab:not(.add)')].map(t => t.textContent.replace('●', '')),
      layers: document.querySelectorAll('#ctl select option').length,
      note: document.querySelector('#ctl div.note')?.innerText.replace(/\\n/g, ' '),
      banner: document.querySelector('#banner')?.innerText ?? null,
      canvas: cv && [cv.width, cv.height],
      painted: cv ? (() => { const d = cv.getContext('2d').getImageData(0, 0, cv.width, cv.height).data;
        let n = 0; for (let i = 3; i < d.length; i += 4 * 97) if (d[i] > 0) n++; return n; })() : 0,
      dots: document.querySelectorAll('#map [role=button]').length,
    };
  })()`);
  log("state:", s);
  assert.equal(s.tabs.length, CERTAIN ? 1 : 2, "the pairing is a tab of its own");
  assert(/\d+ cells in view/.test(s.note), `the legend counts the cells in view: ${s.note}`);
  assert(s.painted > 100, "the overlay's canvas actually painted");

  const top = "document.querySelector('#ctl').getBoundingClientRect().top - document.querySelector('#tabs').getBoundingClientRect().bottom";
  assert((await evaluate(top)) >= 0, "the panel is under the tab bar, not behind it");
  assert(await evaluate("(p => p.top >= 0 && p.bottom <= innerHeight)(document.querySelector('#ctl').getBoundingClientRect())"), "and whole on the screen");
  const inTab = "(t => t.querySelector('.x').getBoundingClientRect().right <= t.getBoundingClientRect().right)(document.querySelector('#tabs .tab'))";
  assert(await evaluate(inTab), "a tab's close is in it, however long its name");
  await evaluate("document.querySelector('#pull').scrollIntoView({ block: 'end' })");
  const refresh = "document.querySelector('#pull button.refresh')";
  assert.equal(await evaluate("document.querySelector('#pull button').disabled"), !CERTAIN, "the panel spends only where the server was told it may");
  if (CERTAIN) {
    if (!(await evaluate("!!" + refresh))) {
      await evaluate("document.querySelector('#pull button.pull').click()");
      await until("!document.querySelector('#banner') && !!" + refresh, "the pull of what it lacks", 240);
      await evaluate("document.querySelector('#pull').scrollIntoView({ block: 'end' })");
    }
    const old = () => evaluate("document.querySelector('#older').value");
    assert.equal(await old(), "1w", "old is what the settings say");
    await say("#pull input[type=range]", "14");
    await sleep(300);
    assert.equal(await old(), "1y", "the slider's end is what the input reads");
    for (const nothing of ["soon", "0d"]) {
      await say("#older", nothing);
      await sleep(300);
      assert(await evaluate(refresh + ".disabled && document.querySelector('#older').getAttribute('aria-invalid') === 'true'"), nothing + " is no age, and refreshes nothing");
    }
    await say("#older", "3d");
    await sleep(300);
    assert.equal(await evaluate("document.querySelector('#pull input[type=range]').value"), "7", "the slider follows the input");
    fs.writeFileSync("target/smoke/pull.png", Buffer.from((await send("Page.captureScreenshot")).result.data, "base64"));
    const axes = await (await fetch(new URL("studies.json", URL_))).json();
    const shown = axes.locations.find(l => l.startsWith(LOCATION));
    const category = axes.categories.find(c => c.startsWith(CATEGORY));
    const payload = await (await fetch(new URL("payload/" + encodeURIComponent(category) + "/" + encodeURIComponent(shown), URL_))).json();
    conductor.nodes = payload.sampling.nodes.map(n => n.at);
    const searches = 2 * conductor.nodes.length;
    await evaluate(refresh + ".click()");
    // two searches from every node at 8 apiece: whatever is answered, it comes to the same
    const progress = refresh + ".classList.contains('busy') && !!" + refresh + ".querySelector('.spin') && /[1-9]\\d*\\/" + searches + " searches · \\d+ \\/ ~" + 8 * searches + " tokens/.test(" + refresh + ".innerText)";
    await until(progress, "the pull's progress on the button pressed", 40);
    await sleep(300);
    log("pulling:", await evaluate(refresh + ".innerText"));
    const badged = await evaluate(lattice);
    fs.writeFileSync("target/smoke/pulling.png", Buffer.from((await send("Page.captureScreenshot")).result.data, "base64"));
    await until("!document.querySelector('#banner') && !" + refresh + ".disabled", "the refresh", 120);
    assert(!(await evaluate(refresh + ".classList.contains('busy')")), "a pull ended is pressed no longer");
    await sleep(300);
    const ringed = await evaluate(lattice);
    log("lattice:", badged, "→", ringed);
    assert(badged > 1.2 * ringed, "a node a pull asks of is badged while it runs, and ringed after");
    conductor.nodes = null;
    assert.deepEqual(conductor.pulls.map(p => p.again).slice(-1), [{ older_s: 3 * 86400 }], "a pull of what is old enough");
    assert(!(await evaluate("!!document.querySelector('#confirm')")), "asked of nobody");
    await send("Input.dispatchKeyEvent", { type: "keyDown", key: "t", text: "t" });
    await until("!!document.querySelector('#picker')", "the picker again", 20);
    await pick(0, "(no category");
    await pick(1, LOCATION);
    await evaluate("document.querySelector('#picker [data-slot=button]').click()");
    await until("document.querySelectorAll('#tabs .tab:not(.add)').length === 2 && !document.querySelector('#pull button')", "the location alone, whose grid is nobody's to buy");
    assert.deepEqual(errors, [], "no uncaught exceptions");
    log("\nOK — the panel's pull");
    chrome.kill();
    process.exit(0);
  }

  assert(/0 held whole/.test(await evaluate(ctl)), "nothing of the city is held yet");
  // what is open is what the picker opens on
  const run = async () => {
    await send("Input.dispatchKeyEvent", { type: "keyDown", key: "t", text: "t" });
    await until("!!document.querySelector('#picker')", "the picker again", 20);
    await evaluate("[...document.querySelectorAll('#picker [data-slot=button]')].find(b => b.textContent === 'Run').click()");
    await until("!!document.querySelector('#confirm [role=alertdialog]')", "the confirmation", 120);
  };
  const decide = slot => evaluate("document.querySelector('#confirm [data-slot=" + slot + "]').click()");
  await run();
  const asked = await evaluate("document.querySelector('#confirm [role=alertdialog]').innerText");
  log("asked:", asked);
  assert(/at least \d+ searches/.test(asked) && /(oldest \d+ d|Nothing is held)/.test(asked) && /100000/.test(asked), "what a run buys, what it is in place of, and of what balance");
  await decide("alert-dialog-cancel");
  await sleep(1000);
  assert.equal(conductor.pulls.length, 0, "a run not confirmed buys nothing");
  await run();
  await decide("alert-dialog-action");
  await until("/oldest 3 d/i.test(" + ctl + ")", "a map as of the run");
  assert.equal(conductor.pulls.length, 1, "a run is one pull");
  assert.equal(conductor.pulls[0].definition.category.trade.name, CATEGORY.split("·")[0], "of the pairing picked");
  assert.equal(conductor.pulls[0].definition.area.kind, "city", "over the city made");
  assert.equal(conductor.pulls[0].again, "every", "and everything of it");
  assert.equal(await evaluate("document.querySelectorAll('#tabs .tab:not(.add)').length"), 2, "in the tab it was open in");
  assert.equal(await evaluate("document.querySelector('#banner')?.innerText ?? null"), null, "and whole");
  await until("document.querySelectorAll('#map [role=button]').length > 0", "the competitors on the map", 40);

  // the age the panel reads recolours the lattice, and nothing is rebuilt for it
  // whole, in part, not held
  const reuse = async () => (await evaluate("document.querySelector('#reuse').innerText")).match(/\d+/g).map(Number);
  const [whole, , none] = await reuse();
  log("reuse:", await reuse());
  assert(whole > 0 && none === 0, "every node is held whole");
  await say("#older", "1d");
  await until("/^0 held whole/.test(document.querySelector('#reuse').innerText)", "a lattice read against a day", 20);
  assert.deepEqual(await reuse(), [0, whole, 0], "what is three days old is held in part, a day back");
  await say("#older", "1w");
  await until("!/^0 held whole/.test(document.querySelector('#reuse').innerText)", "a lattice read against a week", 20);

  await evaluate("document.querySelector('#grid').click()");
  await until("!/Sampling grid \\(/.test(" + ctl + ")", "the lattice off", 20);
  await sleep(300);
  assert.equal(await evaluate(lattice), 0, "and none of it painted");
  await evaluate("document.querySelector('#grid').click()");
  await until("/Sampling grid \\(/.test(" + ctl + ")", "the lattice on", 20);

  // a fade leaves each cell as opaque as it is high on the ramp, so the heat lets through more map
  const heat = `(() => { const cv = document.querySelector('#map canvas');
    const d = cv.getContext('2d').getImageData(0, 0, cv.width, cv.height).data; let a = 0; for (let i = 3; i < d.length; i += 4 * 13) a += d[i]; return a; })()`;
  const opaque = await evaluate(heat);
  await evaluate("document.querySelector('#fade').click()");
  await sleep(300);
  const faded = await evaluate(heat);
  log("heat alpha:", opaque, "→", faded);
  assert(faded > 0 && faded < opaque, "the faded heat lets through more map, and is still drawn");
  await evaluate("document.querySelector('#fade').click()");

  // the map's corner, which no competitor sits on
  await sleep(1000);
  const at = { x: 1300, y: 700 };
  const click = async (button, buttons) => {
    await send("Input.dispatchMouseEvent", { type: "mousePressed", ...at, button, buttons, clickCount: 1 });
    await send("Input.dispatchMouseEvent", { type: "mouseReleased", ...at, button, buttons: 0, clickCount: 1 });
  };
  // a dot eats what is under it, and the frame is wider than the study, so not every point answers
  let hint = null;
  for (let x = 500; x < 1200 && !hint; x += 45) {
    await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y: 460 });
    await sleep(200);
    hint = await evaluate("(h => h.style.display === 'block' ? h.textContent : null)(document.querySelector('#map .gop-hint'))");
  }
  log("hint:", hint);
  assert(/pressure/.test(hint), "a cell under the cursor says what is known of it");
  await click("left", 1);
  await sleep(1000);
  assert(!(await evaluate("!!document.getElementById('report')")), "a left click on the map leaves nothing");
  await evaluate("window.addEventListener('contextmenu', e => { window.menu = e; }, true)");
  await click("right", 2);
  await until("!!document.getElementById('report')", "a card for the right click", 20);
  assert(await evaluate("window.menu.defaultPrevented"), "and the browser's own menu stays shut");
  log("card:", await evaluate("document.getElementById('report').innerText.slice(0, 120)"));

  // a competitor's card ranks it over the city, as a study of its own, bought like any other
  await evaluate("document.querySelector('#map [role=button]').click()");
  await until("!!document.querySelector('#competitor')", "the competitor's card", 20);
  await evaluate("document.querySelector('#rankIt').click()");
  await until("document.querySelectorAll('#tabs .tab:not(.add)').length === 3 && /Rank of Plomberie de la fumée/i.test(" + ctl + ")", "the ranking's tab", 240);
  await run();
  await decide("alert-dialog-action");
  await until("/ARP\\s+1\\.0/.test(" + ctl + ")", "its rank, node by node", 240);
  assert.equal(conductor.pulls[1].definition.target.place_id, "smoke", "a ranking of the business clicked");
  assert((await evaluate(lattice)) > 0, "its badges are painted");
  fs.writeFileSync("target/smoke/rank.png", Buffer.from((await send("Page.captureScreenshot")).result.data, "base64"));

  // a step of its own is a location of its own, whose searches are sold at the premium a point's are
  await send("Input.dispatchKeyEvent", { type: "keyDown", key: "2", text: "2" });
  await until("/Sampling grid \\(/.test(" + ctl + ") && !!document.querySelector('#step')", "the pairing again", 20);
  await evaluate("(e => { e.value = '800'; e.dispatchEvent(new Event('change', { bubbles: true })); })(document.querySelector('#step'))");
  await until("document.querySelectorAll('#tabs .tab:not(.add)').length === 4 && /800 m apart/.test(" + ctl + ") && /premium/.test(" + ctl + ")", "the city at 800 m", 240);
  const axes = await (await fetch(new URL("studies.json", URL_))).json();
  assert(axes.locations.some(l => l.startsWith(LOCATION) && l.endsWith("· 800 m step")), `a location named by its step: ${axes.locations}`);
  await run();
  const stepped = await evaluate("document.querySelector('#confirm [role=alertdialog]').innerText");
  log("asked:", stepped);
  const [, n, tokens] = stepped.match(/at least (\d+) searches, (\d+) tokens/);
  assert.equal(Number(tokens), Number(n) * Math.ceil(8 * 1200 / 1000), "each search at the unshared premium");
  await decide("alert-dialog-cancel");

  const forged = await fetch(new URL("run/" + encodeURIComponent(CATEGORY) + "/" + LOCATION, URL_), { method: "POST", headers: { origin: "http://evil.example", "content-type": "application/json" }, body: JSON.stringify("every") });
  assert.equal(forged.status, 403, "another site's page runs nothing");
  const point = { kind: "point", slug: "evil", country: "FR", center: AT, radius_m: 1000, sampling: "lattice" };
  const made = await fetch(new URL("area", URL_), { method: "POST", headers: { origin: "http://evil.example", "content-type": "application/json" }, body: JSON.stringify(point) });
  assert.equal(made.status, 403, "nor makes an area");
  const local = await fetch(new URL("area", URL_), { method: "POST", headers: { origin: `http://localhost:${new URL(URL_).port}`, "content-type": "application/json" }, body: JSON.stringify(point) });
  assert.equal(local.status, 200, "this page, opened as localhost, makes one");

  assert.deepEqual(errors, [], "no uncaught exceptions");
  log("\nOK — all assertions passed");
  chrome.kill();
  process.exit(0);
}

main().catch(e => { console.error("FAIL:", e.message); chrome.kill(); process.exit(1); });
