#!/usr/bin/env node
// Paired offline WebGL viewer benchmark. PLAYWRIGHT points to installed module.
// Usage: PLAYWRIGHT=... node scripts/benchmark_viewer.cjs --baseline TEMPLATE --candidate TEMPLATE --assets VIEWER_A,VIEWER_B --out NEW.json [--samples 5]
const fs = require("node:fs"),
  path = require("node:path"),
  crypto = require("node:crypto");
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");
const args = Object.fromEntries(
  process.argv
    .slice(2)
    .reduce(
      (a, v, i, s) => (i % 2 === 0 ? [...a, [v.slice(2), s[i + 1]]] : a),
      [],
    ),
);
if (!args.assets || !args.out || !args.baseline)
  throw Error("Requires --assets, --baseline and --out");
const sources = args.assets.split(",");
const samples = Number(args.samples || 5),
  templates = [
    ["baseline", args.baseline],
    ...(args.candidate ? [["candidate", args.candidate]] : []),
  ];
if (!Number.isSafeInteger(samples) || samples < 1) throw Error("Invalid sample count");
if (fs.existsSync(args.out)) throw Error("Refusing overwrite");
const digest = (s) => crypto.createHash("sha256").update(s).digest("hex");
(async () => {
  const browser = await chromium.launch({
    channel: "chrome",
    headless: true,
    args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
  });
  const report = {
    executor: "Chrome headless / ANGLE SwiftShader",
    browser_version: browser.version(),
    viewport: [1000, 700],
    deviceScaleFactor: 1,
    samples,
    method:
      "Alternate baseline/candidate order each sample; two untimed warmup passes; CPU dispatch and complete dispatch+gl.finish+1px readback, full exact pixel SHA256 outside timing; upload bytes during dispatch only",
    assets: [],
  };
  try {
    for (const asset of sources) {
      const html = fs.readFileSync(asset, "utf8"),
        json = html.match(
          /<script type="application\/json" id="mesh-data">([\s\S]*?)<\/script>/,
        )[1];
      const pages = {};
      const entry = { asset, snapshot_sha256: digest(json), variants: {} };
      report.assets.push(entry);
      for (const [name, file] of templates) {
        const template = fs.readFileSync(file, "utf8"),
          errors = [];
        const page = await browser.newPage({
          viewport: { width: 1000, height: 700 },
          deviceScaleFactor: 1,
        });
        pages[name] = page;
        page.on("pageerror", (e) => errors.push(e.message));
        await page.route("http://localhost/viewer", (route) =>
          route.fulfill({
            contentType: "text/html",
            body: template.replace("__MESH_SNAPSHOT__", () => json),
          }),
        );
        await page.goto("http://localhost/viewer");
        await page.waitForFunction(() => !!window.meshViewer);
        await page.waitForFunction(
          () =>
            loadedTextures.size ===
            (hasUVs
              ? [...textureKeys].filter((k) =>
                  /^data:image\/png;base64,/.test(
                    snapshot.viewer?.textures?.[k] || "",
                  ),
                ).length
              : 0),
        );
        await page.evaluate(async () => {
          draw();
          gl.finish();
          window.__uploads = { calls: 0, bytes: 0 };
          for (const name of ["bufferData", "bufferSubData"]) {
            const original = gl[name].bind(gl);
            gl[name] = (...a) => {
              __uploads.calls++;
              const data = a[name === "bufferData" ? 1 : 2];
              __uploads.bytes +=
                typeof data === "number"
                  ? data
                  : a[4] !== undefined
                    ? a[4] * (data.BYTES_PER_ELEMENT || 1)
                    : (data?.byteLength || 0) -
                      (a[3] || 0) * (data?.BYTES_PER_ELEMENT || 1);
              return original(...a);
            };
          }
          window.__bench = async (mode, view, wire, kind, point) => {
            document.querySelector("[data-view=" + view + "]").onclick();
            document.getElementById("wire").checked = wire;
            document.getElementById("surface-mode").value = mode;
            document.getElementById("surface-mode").onchange();
            select(
              kind === "clear"
                ? faceIds[0]
                : kind === "change"
                  ? faceIds.at(-1)
                  : null,
            );
            gl.finish();
            gl.readPixels(
              0,
              0,
              1,
              1,
              gl.RGBA,
              gl.UNSIGNED_BYTE,
              new Uint8Array(4),
            );
            const rect = canvas.getBoundingClientRect();
            __uploads.calls = 0;
            __uploads.bytes = 0;
            const t = performance.now();
            if (kind === "mode") {
              document.getElementById("surface-mode").value =
                mode === "material" ? "clay" : "material";
              document.getElementById("surface-mode").onchange();
            } else if (kind === "clear") {
              select(null);
            } else {
              pick({
                clientX: rect.left + rect.width * point[0],
                clientY: rect.top + rect.height * point[1],
              });
            }
            const cpu = performance.now() - t;
            gl.finish();
            const pixel = new Uint8Array(4);
            gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
            const complete = performance.now() - t;
            const uploads = { ...__uploads };
            const pixels = new Uint8Array(canvas.width * canvas.height * 4);
            gl.readPixels(
              0,
              0,
              canvas.width,
              canvas.height,
              gl.RGBA,
              gl.UNSIGNED_BYTE,
              pixels,
            );
            return {
              cpu_ms: cpu,
              complete_ms: complete,
              uploads,
              selected,
              selection: document.getElementById("selection").textContent,
              width: canvas.width,
              height: canvas.height,
              pixel_sha256: Array.from(
                new Uint8Array(await crypto.subtle.digest("SHA-256", pixels)),
              )
                .map((x) => x.toString(16).padStart(2, "0"))
                .join(""),
              error: gl.getError(),
            };
          };
          window.__points = [];
          const r = canvas.getBoundingClientRect();
          for (const p of [
            [0.5, 0.5],
            [0.4, 0.4],
            [0.6, 0.6],
            [0.3, 0.5],
            [0.7, 0.5],
            [0.5, 0.3],
            [0.5, 0.7],
          ]) {
            pick({
              clientX: r.left + r.width * p[0],
              clientY: r.top + r.height * p[1],
            });
            if (selected !== null) __points.push(p);
          }
          select(null);
        });
        entry.variants[name] = {
          template_sha256: digest(template),
          errors,
          points: await page.evaluate(() => __points),
          results: [],
        };
      }
      const points = entry.variants.baseline.points;
      if (!points.length) throw Error("No foreground points for " + asset);
      const hasUv = await pages.baseline.evaluate(() => hasUVs);
      const cases = [
        ["material", "iso", false, "pick", points[0]],
        ["normals", "iso", false, "pick", points.at(-1)],
        ["clay", "front", true, "pick", [0.5, 0.5]],
        [hasUv ? "uv" : "clay", "top", true, "pick", [0.5, 0.5]],
        ["material", "iso", true, "mode", points[0]],
        [hasUv ? "uv" : "clay", "front", false, "mode", points[0]],
        ["normals", "top", true, "mode", points[0]],
        ["clay", "iso", false, "pick", [0.01, 0.01]],
        ["material", "iso", false, "clear", points[0]],
        ["material", "iso", true, "change", points[0]],
        ["clay", "iso", false, "mode", points[0]],
      ];
      async function run(name, c, index, sample) {
        const result = await pages[name].evaluate((c) => __bench(...c), c);
        if (sample >= 0)
          entry.variants[name].results.push({
            case: index,
            input: c,
            sample,
            ...result,
          });
      }
      for (let w = 0; w < 2; w++)
        for (let i = 0; i < cases.length; i++)
          for (const [name] of templates) await run(name, cases[i], i, -1);
      for (let s = 0; s < samples; s++)
        for (let i = 0; i < cases.length; i++)
          for (const [name] of s % 2 ? [...templates].reverse() : templates)
            await run(name, cases[i], i, s);
      for (const [name] of templates) await pages[name].close();
      if (entry.variants.candidate) {
        entry.exact = Object.values(entry.variants).every((v) => !v.errors.length) && entry.variants.baseline.results.every((v, i) => {
          const c = entry.variants.candidate.results[i];
          return (
            v.pixel_sha256 === c.pixel_sha256 &&
            v.selected === c.selected &&
            v.selection === c.selection &&
            v.width === c.width &&
            v.height === c.height &&
            v.error === 0 &&
            c.error === 0
          );
        });
      }
      for (const variant of Object.values(entry.variants)) {
        variant.summary = {
          sum_case_median_cpu_ms: 0,
          sum_case_median_complete_ms: 0,
          cases: cases.map((input, index) => {
            const rows = variant.results.filter((r) => r.case === index);
            const cpu = median(rows.map((r) => r.cpu_ms));
            const complete = median(rows.map((r) => r.complete_ms));
            return {
              index,
              input,
              cpu_ms: cpu,
              complete_ms: complete,
              cpu_range_ms: [
                Math.min(...rows.map((r) => r.cpu_ms)),
                Math.max(...rows.map((r) => r.cpu_ms)),
              ],
              complete_range_ms: [
                Math.min(...rows.map((r) => r.complete_ms)),
                Math.max(...rows.map((r) => r.complete_ms)),
              ],
              upload_calls: rows[0].uploads.calls,
              upload_bytes: rows[0].uploads.bytes,
            };
          }),
        };
        variant.summary.sum_case_median_cpu_ms = variant.summary.cases.reduce(
          (s, r) => s + r.cpu_ms,
          0,
        );
        variant.summary.sum_case_median_complete_ms =
          variant.summary.cases.reduce((s, r) => s + r.complete_ms, 0);
      }
      console.log(
        JSON.stringify({
          asset,
          exact: entry.exact,
          variants: Object.fromEntries(
            Object.entries(entry.variants).map(([n, v]) => [
              n,
              {
                foreground_points: v.points,
                median_complete_ms: median(v.results.map((r) => r.complete_ms)),
              },
            ]),
          ),
        }),
      );
    }
    fs.writeFileSync(args.out, JSON.stringify(report, null, 2) + "\n");
    if (report.assets.some((a) => a.exact === false)) process.exitCode = 2;
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
function median(a) {
  a.sort((x, y) => x - y);
  return a[Math.floor(a.length / 2)];
}
