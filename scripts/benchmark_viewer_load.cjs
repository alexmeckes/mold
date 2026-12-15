#!/usr/bin/env node
// Fresh real-document navigations. Example: --baseline a.html,b.html --candidate c.html,d.html
// --png-counts 0,1 --out artifacts/local/FRESH/report.json [--angle metal]
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const crypto = require("node:crypto");
const assert = require("node:assert/strict");
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");
const args = {};
for (let i = 2; i < process.argv.length; i += 2) {
  if (!process.argv[i].startsWith("--") || !process.argv[i + 1])
    throw Error("Expected --key value");
  args[process.argv[i].slice(2)] = process.argv[i + 1];
}
for (const key of ["baseline", "candidate", "png-counts", "out"])
  if (!args[key]) throw Error("Requires --" + key);
if (fs.existsSync(args.out)) throw Error("Refusing overwrite");
const variants = ["baseline", "candidate"];
const files = Object.fromEntries(variants.map((n) => [n, args[n].split(",")]));
const counts = args["png-counts"].split(",").map(Number);
if (
  !counts.length ||
  counts.some((n) => !Number.isInteger(n) || n < 0) ||
  variants.some((n) => files[n].length !== counts.length)
)
  throw Error("File and PNG count lists must match");
const angle = args.angle || "metal";
if (!["metal", "swiftshader"].includes(angle)) throw Error("Invalid angle");
const sha = (b) => crypto.createHash("sha256").update(b).digest("hex");
(async () => {
  let instrumentedDir;
  let browser;
  try {
    // All file IO, source instrumentation and source hashing precede browser navigation.
    instrumentedDir = fs.mkdtempSync(
      path.join(path.dirname(path.resolve(args.out)), "load-probe-"),
    );
    const sources = variants.map((name, variantIndex) =>
      files[name].map((file, fileIndex) => {
        const source = fs.readFileSync(file, "utf8");
        const boundary = /\n}\nfunction select\(id\)\s*\{/g;
        if (
          [...source.matchAll(boundary)].length !== 1 ||
          !source.includes("function draw() {")
        )
          throw Error("Unknown draw boundary: " + file);
        let body = source.replace(
          boundary,
          "\nwindow.__captureFirstFrame(gl, loadedTextures.size);\n}\nfunction select(id) {",
        );
        body = body.replace(
          "const snapshot=JSON.parse(",
          "window.__parse_start_ms=performance.now();\nconst snapshot=JSON.parse(",
        );
        body = body.replace(
          "const canvas=document.",
          "window.__snapshot_ready_ms=performance.now();\nconst canvas=document.",
        );
        body = body.replace(
          "function shader(kind,source){",
          "function shader(kind,source){window.__shader_start_ms ??= performance.now();",
        );
        const instrumented = path.join(
          instrumentedDir,
          variantIndex + "-" + fileIndex + ".html",
        );
        fs.writeFileSync(instrumented, body, { flag: "wx" });
        return {
          file: path.resolve(file),
          sha256: sha(source),
          url: pathToFileURL(instrumented).href,
        };
      }),
    );
    browser = await chromium.launch({
      channel: "chrome",
      headless: true,
      args: [
        "--use-gl=angle",
        "--use-angle=" + angle,
        ...(angle === "swiftshader" ? ["--enable-unsafe-swiftshader"] : []),
      ],
    });
    const report = {
      executor: "Chrome headless / ANGLE " + angle,
      browser_version: browser.version(),
      viewport: [800, 600],
      paired_samples: 9,
      excluded_warmup_pairs: 1,
      method:
        "Each sample creates a fresh page and navigates a prewritten instrumented real HTML file via file://. Identical end-of-draw probe is inserted before scripts run. First draw with the fixture expected loaded PNG count performs a synchronous 1px GPU readback; performance.now since navigation time origin is recorded immediately afterward. Full framebuffer readback follows in that same draw task, outside timing. Snapshot encoding, hashing and alias checks run afterward. No geometry reset or reuse. Pair order alternates, with one excluded warmup pair. Instrumentation writes and source hashing precede navigation; local file loading is inside timing. Pixel and structural snapshot SHA-256 run inside the browser after capture; only digests cross Playwright.",
      fixtures: [],
    };
    for (let index = 0; index < counts.length; index++) {
      const entry = {
        expected_png_count: counts[index],
        sources: Object.fromEntries(
          variants.map((n, i) => [
            n,
            { file: sources[i][index].file, sha256: sources[i][index].sha256 },
          ]),
        ),
        samples: [],
      };
      report.fixtures.push(entry);
      for (let round = -1; round < 9; round++) {
        for (const name of round % 2 ? [...variants].reverse() : variants) {
          const page = await browser.newPage({
            viewport: { width: 800, height: 600 },
            deviceScaleFactor: 1,
          });
          const errors = [];
          page.on("pageerror", (e) => errors.push(e.message));
          try {
            await page.addInitScript(
              ({ expected }) => {
                window.__captureFirstFrame = (gl, loaded) => {
                  if (window.__firstFrame || loaded !== expected) return;
                  const pixel = new Uint8Array(4);
                  gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
                  const complete_ms = performance.now();
                  const pixels = new Uint8Array(
                    gl.drawingBufferWidth * gl.drawingBufferHeight * 4,
                  );
                  gl.readPixels(
                    0,
                    0,
                    gl.drawingBufferWidth,
                    gl.drawingBufferHeight,
                    gl.RGBA,
                    gl.UNSIGNED_BYTE,
                    pixels,
                  );
                  const ext = gl.getExtension("WEBGL_debug_renderer_info");
                  window.__firstFrame = {
                    complete_ms,
                    width: gl.drawingBufferWidth,
                    height: gl.drawingBufferHeight,
                    loaded,
                    pixels,
                    error: gl.getError(),
                    renderer: gl.getParameter(
                      ext ? ext.UNMASKED_RENDERER_WEBGL : gl.RENDERER,
                    ),
                  };
                };
              },
              { expected: counts[index] },
            );
            await page.goto(sources[variants.indexOf(name)][index].url, {
              waitUntil: "load",
            });
            await page.waitForFunction(
              () => window.__firstFrame && window.meshViewer,
              null,
              { timeout: 60000 },
            );
            const result = await page.evaluate(async () => {
              const frame = window.__firstFrame;
              // Structural token encoding preserves key order, array shape, IDs and every f64 bit, including -0.
              const bits = new DataView(new ArrayBuffer(8));
              function encode(value) {
                if (typeof value === "number") {
                  bits.setFloat64(0, value);
                  return [
                    "f64",
                    bits.getUint32(0).toString(16).padStart(8, "0") +
                      bits.getUint32(4).toString(16).padStart(8, "0"),
                  ];
                }
                if (Array.isArray(value)) return ["array", value.map(encode)];
                if (value && typeof value === "object")
                  return [
                    "object",
                    Object.entries(value).map(([k, v]) => [k, encode(v)]),
                  ];
                return [typeof value, value];
              }
              const snapshot = meshViewer.snapshot;
              const seen = new Set();
              let corner_arrays_independent = true;
              function visit(a) {
                if (!Array.isArray(a)) return;
                if (seen.has(a)) corner_arrays_independent = false;
                seen.add(a);
                for (const v of a) visit(v);
              }
              for (const key of ["corner_normals", "corner_uvs"])
                if (snapshot[key]) visit(snapshot[key]);
              // Exercise mutability, restoring even signed zero exactly; identity traversal checks every corner.
              let corner_mutation_verified = true;
              for (const key of ["corner_normals", "corner_uvs"]) {
                const leaf = snapshot[key]?.[0]?.[0];
                if (!Array.isArray(leaf) || !leaf.length) continue;
                const prior = leaf[0];
                leaf[0] = prior === 123456789 ? 987654321 : 123456789;
                corner_mutation_verified &&= !Object.is(leaf[0], prior);
                leaf[0] = prior;
                corner_mutation_verified &&= Object.is(leaf[0], prior);
              }
              const digest = async (bytes) =>
                Array.from(
                  new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
                  (n) => n.toString(16).padStart(2, "0"),
                ).join("");
              const { pixels, ...metadata } = frame;
              return {
                ...metadata,
                pixel_sha256: await digest(pixels),
                snapshot_sha256: await digest(
                  new TextEncoder().encode(JSON.stringify(encode(snapshot))),
                ),
                corner_arrays_independent,
                corner_mutation_verified,
                parse_start_ms: window.__parse_start_ms,
                snapshot_ready_ms: window.__snapshot_ready_ms,
                shader_start_ms: window.__shader_start_ms,
              };
            });
            assert.equal(result.loaded, counts[index]);
            assert.equal(result.error, 0);
            assert.equal(errors.length, 0, errors.join("\n"));
            assert.ok(
              result.corner_arrays_independent &&
                result.corner_mutation_verified,
              "Corner arrays must remain independent and mutable",
            );
            if (angle === "metal")
              assert.ok(
                /metal/i.test(result.renderer) &&
                  !/swiftshader|software|llvmpipe/i.test(result.renderer),
                result.renderer,
              );
            const sample = { ...result, round, variant: name };
            if (round >= 0) entry.samples.push(sample);
          } finally {
            await page.close();
          }
        }
      }
      const baseline = entry.samples.filter((s) => s.variant === "baseline");
      const candidate = entry.samples.filter((s) => s.variant === "candidate");
      entry.exact = baseline.every((b, i) =>
        ["pixel_sha256", "snapshot_sha256", "width", "height"].every(
          (k) => b[k] === candidate[i][k],
        ),
      );
      const median = (a) =>
        [...a].sort((a, b) => a - b)[Math.floor(a.length / 2)];
      entry.median_ms = Object.fromEntries(
        variants.map((n) => [
          n,
          median(
            entry.samples
              .filter((s) => s.variant === n)
              .map((s) => s.complete_ms),
          ),
        ]),
      );
      entry.median_paired_delta_ms = median(
        baseline.map((b, i) => candidate[i].complete_ms - b.complete_ms),
      );
      console.log(
        JSON.stringify({
          fixture: index,
          exact: entry.exact,
          median_ms: entry.median_ms,
        }),
      );
    }
    fs.writeFileSync(args.out, JSON.stringify(report, null, 2) + "\n", {
      flag: "wx",
    });
    if (report.fixtures.some((f) => !f.exact)) process.exitCode = 2;
  } finally {
    try {
      if (browser) await browser.close();
    } finally {
      if (instrumentedDir)
        fs.rmSync(instrumentedDir, { recursive: true, force: true });
    }
  }
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
