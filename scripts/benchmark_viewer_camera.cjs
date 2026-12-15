#!/usr/bin/env node
// PLAYWRIGHT=/path/to/playwright node scripts/benchmark_viewer_camera.cjs \
//   --baseline TEMPLATE --candidate TEMPLATE --assets SNAPSHOT_A,SNAPSHOT_B --out NEW.json
const fs = require("node:fs"),
  crypto = require("node:crypto");
const assert = require("node:assert/strict");
const { chromium } = require(process.env.PLAYWRIGHT || "playwright");
const args = Object.fromEntries(
  process.argv
    .slice(2)
    .reduce(
      (a, v, i, s) => (i % 2 ? a : [...a, [v.replace(/^--/, ""), s[i + 1]]]),
      [],
    ),
);
for (const key of ["baseline", "candidate", "assets", "out"])
  if (!args[key]) throw Error("Requires --" + key);
if (fs.existsSync(args.out)) throw Error("Refusing overwrite");
const rounds = Number(args.rounds || 3);
if (!Number.isInteger(rounds) || rounds < 1 || rounds > 10)
  throw Error("Invalid rounds (1..10)");
const sha = (s) => crypto.createHash("sha256").update(s).digest("hex");
const angle = args.angle || "swiftshader";
if (!["metal", "swiftshader"].includes(angle)) throw Error("Invalid --angle");
const policy = args.policy || "immediate";
if (!["immediate", "coalesced"].includes(policy))
  throw Error("Invalid --policy");
const variants = ["baseline", "candidate"];
const cases = ["orbit", "wheel", "pan"]
  .flatMap((kind) =>
    [1, 4].map((events) => ({ kind, events, public_draw: false })),
  )
  .concat([
    { kind: "orbit", events: 4, public_draw: true },
    { kind: "orbit", events: 1, unchanged: true, public_draw: false },
    { kind: "wheel", events: 1, unchanged: true, public_draw: false },
  ]);
(async () => {
  const browser = await chromium.launch({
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
    rounds,
    policy,
    cases,
    method:
      "Real registered DOM pointermove/wheel handlers; pointerdown via Playwright mouse. Each case resets camera; one or four input events in one animation callback. Full framebuffer readback in the same paint as synchronous or queued rendering, before discard. End-to-end starts immediately before the first event, includes any queued animation wait and GPU completion with 1px readback. Full framebuffer readback and SHA256 are outside timing. Alternate variant order each round. Fixed viewport; ResizeObserver disconnected after settling. Public draw case also drains the following paint to detect redundant queued draws. Zero-delta drag and maximum-clamped wheel cases draw and finish an identical setup image in the input paint before resetting counters and starting the timer, permitting immediate zero-draw readback without preserving the drawing buffer.",
    assets: [],
  };
  try {
    for (const asset of args.assets.split(",")) {
      const source = fs.readFileSync(asset, "utf8");
      const match = source.match(
        /<script type="application\/json" id="mesh-data">([\s\S]*?)<\/script>/,
      );
      if (!match) throw Error("Missing mesh-data: " + asset);
      const json = match[1],
        pages = {},
        entry = { asset, snapshot_sha256: sha(json), variants: {} };
      report.assets.push(entry);
      for (const name of variants) {
        const template = fs.readFileSync(args[name], "utf8"),
          errors = [];
        if (!template.includes("__MESH_SNAPSHOT__"))
          throw Error("Expected template placeholder: " + args[name]);
        const page = await browser.newPage({
          viewport: { width: 800, height: 600 },
          deviceScaleFactor: 1,
        });
        pages[name] = page;
        page.on("pageerror", (e) => errors.push(e.message));
        await page.addInitScript(() => {
          window.__resizeObservers = [];
          const Original = ResizeObserver;
          window.ResizeObserver = class extends Original {
            constructor(cb) {
              super(cb);
              __resizeObservers.push(this);
            }
          };
        });
        await page.route("http://localhost/viewer", (r) =>
          r.fulfill({
            contentType: "text/html",
            body: template.replace("__MESH_SNAPSHOT__", () => json),
          }),
        );
        await page.goto("http://localhost/viewer");
        await page.waitForFunction(
          () =>
            window.meshViewer &&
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
          await new Promise((r) =>
            requestAnimationFrame(() => requestAnimationFrame(r)),
          );
          __resizeObservers.forEach((o) => o.disconnect());
          if (gl.getContextAttributes().preserveDrawingBuffer)
            throw Error("Requires preserveDrawingBuffer false");
          window.__counts = {
            draw_calls: 0,
            shadow_passes: 0,
            clears: 0,
            color_frames: 0,
          };
          for (const method of [
            "drawArrays",
            "drawElements",
            "drawArraysInstanced",
            "drawElementsInstanced",
          ]) {
            const original = gl[method].bind(gl);
            gl[method] = (...a) => {
              __counts.draw_calls++;
              return original(...a);
            };
          }
          const bind = gl.bindFramebuffer.bind(gl);
          gl.bindFramebuffer = (target, fb) => {
            if (fb && target === gl.FRAMEBUFFER) __counts.shadow_passes++;
            return bind(target, fb);
          };
          const clear = gl.clear.bind(gl);
          gl.clear = (bits) => {
            __counts.clears++;
            if (bits & gl.COLOR_BUFFER_BIT) __counts.color_frames++;
            return clear(bits);
          };
          window.__initial = {
            yaw,
            pitch,
            distance,
            center: [...center],
            fitted,
          };
          window.__camera = () => ({
            yaw,
            pitch,
            distance,
            center: [...center],
            fitted,
            ...camera(),
          });
          window.__runCamera = async (spec) => {
            let start,
              dispatch_ms,
              capture_ms,
              pixels,
              state,
              error,
              counts,
              initial_draws;
            const capture = () => {
              gl.readPixels(
                0,
                0,
                1,
                1,
                gl.RGBA,
                gl.UNSIGNED_BYTE,
                new Uint8Array(4),
              );
              capture_ms = performance.now() - start;
              pixels = new Uint8Array(canvas.width * canvas.height * 4);
              gl.readPixels(
                0,
                0,
                canvas.width,
                canvas.height,
                gl.RGBA,
                gl.UNSIGNED_BYTE,
                pixels,
              );
              state = __camera();
              error = gl.getError();
              counts = { ...__counts };
            };
            await new Promise((resolve) =>
              requestAnimationFrame(() => {
                const x = drag?.x || 200,
                  y = drag?.y || 200;
                // Keep a valid setup image in this paint for zero-draw events.
                // Flush setup work before starting the event timer.
                if (spec.unchanged) {
                  if (spec.kind === "wheel") {
                    fitted = false;
                    distance = Math.max(radius * 30, fitDistance() * 4);
                  }
                  meshViewer.draw();
                  gl.finish();
                }
                Object.assign(__counts, {
                  draw_calls: 0,
                  shadow_passes: 0,
                  clears: 0,
                  color_frames: 0,
                });
                start = performance.now();
                for (let i = 1; i <= spec.events; i++) {
                  if (spec.kind === "wheel")
                    canvas.dispatchEvent(
                      new WheelEvent("wheel", {
                        deltaY: 12,
                        bubbles: true,
                        cancelable: true,
                      }),
                    );
                  else
                    canvas.dispatchEvent(
                      new PointerEvent("pointermove", {
                        pointerId: drag.pointerId,
                        clientX: x + (spec.unchanged ? 0 : i * 3),
                        clientY: y + (spec.unchanged ? 0 : i * 2),
                        shiftKey: spec.kind === "pan",
                        buttons: 1,
                        bubbles: true,
                      }),
                    );
                }
                if (spec.public_draw) meshViewer.draw();
                dispatch_ms = performance.now() - start;
                initial_draws = __counts.draw_calls;
                if (initial_draws || spec.unchanged) {
                  capture();
                  resolve();
                } else
                  requestAnimationFrame(() => {
                    capture();
                    resolve();
                  });
              }),
            );
            // Drain queued work after the synchronous public draw. Do not hash a discarded buffer.
            await new Promise((resolve) => requestAnimationFrame(resolve));
            const drained_counts = { ...__counts },
              drained_error = gl.getError();
            const pixel_sha256 = Array.from(
              new Uint8Array(await crypto.subtle.digest("SHA-256", pixels)),
              (n) => n.toString(16).padStart(2, "0"),
            ).join("");
            return {
              dispatch_ms,
              complete_ms: capture_ms,
              initial_draws,
              counts,
              drained_counts,
              drained_error,
              camera: state,
              error,
              width: canvas.width,
              height: canvas.height,
              pixel_sha256,
            };
          };
        });
        const renderer = await page.evaluate(() => {
          const ext = gl.getExtension("WEBGL_debug_renderer_info");
          return ext
            ? gl.getParameter(ext.UNMASKED_RENDERER_WEBGL)
            : gl.getParameter(gl.RENDERER);
        });
        if (angle === "metal" && !/metal/i.test(renderer))
          throw Error("Expected Metal renderer, got " + renderer);
        if (
          angle === "metal" &&
          /swiftshader|software|llvmpipe/i.test(renderer)
        )
          throw Error("Software renderer fallback: " + renderer);
        entry.variants[name] = {
          renderer,
          template: args[name],
          template_sha256: sha(template),
          errors,
          results: [],
        };
      }
      for (let round = -1; round < rounds; round++)
        for (let index = 0; index < cases.length; index++)
          for (const name of round % 2 ? [...variants].reverse() : variants) {
            const page = pages[name],
              spec = cases[index];
            await page.evaluate(async () => {
              yaw = __initial.yaw;
              pitch = __initial.pitch;
              distance = __initial.distance;
              center = [...__initial.center];
              fitted = __initial.fitted;
              fitCache = null;
              select(null);
              document.getElementById("surface-mode").value = "material";
              meshViewer.draw();
              await new Promise((r) =>
                requestAnimationFrame(() => requestAnimationFrame(r)),
              );
            });
            if (spec.kind !== "wheel") {
              await page.mouse.move(200, 200);
              await page.mouse.down();
            }
            const result = await page.evaluate(
              (spec) => __runCamera(spec),
              spec,
            );
            if (spec.kind !== "wheel") await page.mouse.up();
            const expectedFrames =
              name === "candidate"
                ? spec.unchanged
                  ? 0
                  : policy === "coalesced"
                    ? 1
                    : spec.events + Number(spec.public_draw)
                : spec.events + Number(spec.public_draw);
            assert.equal(
              result.counts.color_frames,
              expectedFrames,
              `${asset} ${name} case ${index} color frames`,
            );
            assert.equal(
              result.drained_counts.color_frames,
              expectedFrames,
              `${asset} ${name} case ${index} drained color frames`,
            );
            if (round >= 0)
              entry.variants[name].results.push({
                round,
                case: index,
                ...result,
              });
          }
      entry.exact =
        entry.variants.baseline.results.every((b, i) => {
          const c = entry.variants.candidate.results[i];
          return (
            b.pixel_sha256 === c.pixel_sha256 &&
            JSON.stringify(b.camera) === JSON.stringify(c.camera) &&
            b.width === c.width &&
            b.height === c.height &&
            b.error === 0 &&
            c.error === 0 &&
            b.drained_error === 0 &&
            c.drained_error === 0
          );
        }) && variants.every((n) => !entry.variants[n].errors.length);
      for (const name of variants) await pages[name].close();
      console.log(JSON.stringify({ asset, exact: entry.exact }));
    }
    fs.writeFileSync(args.out, JSON.stringify(report, null, 2) + "\n", {
      flag: "wx",
    });
    if (report.assets.some((a) => !a.exact)) process.exitCode = 2;
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
