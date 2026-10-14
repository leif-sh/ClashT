import { parseArgs } from "node:util";
import { createRequire } from "node:module";
import { createServer } from "node:http";
import { readFile, writeFile, mkdir } from "node:fs/promises";
import { resolve, extname, sep } from "node:path";
import { log } from "node:console";

const { values } = parseArgs({
  options: {
    baseline: { type: "string" },
    candidate: { type: "string", default: "dist" },
    "playwright-module": { type: "string" },
    output: { type: "string", default: ".tools/performance" },
  },
});
if (!values.baseline || !values["playwright-module"])
  throw new Error(
    "Pass --baseline <dist> and --playwright-module <installed playwright directory>",
  );
const { chromium } = createRequire(import.meta.url)(
  resolve(values["playwright-module"]),
);
await mkdir(values.output, { recursive: true });

function fixture() {
  const api = globalThis;
  api.document.addEventListener(
    "click",
    (event) => {
      if (event.target.closest?.(".sidebar a"))
        api.performance.mark("route-start");
    },
    true,
  );
  api.document.addEventListener(
    "input",
    () => api.performance.mark("search-start"),
    true,
  );
  const readyObserver = new api.MutationObserver(() => {
    if (
      api.document.querySelector(".summary-proxy strong")?.textContent ===
      "Node 00000"
    ) {
      readyObserver.disconnect();
      api.requestAnimationFrame(() =>
        api.requestAnimationFrame(() => {
          api.__dashboardReady = api.performance.now();
        }),
      );
    }
  });
  readyObserver.observe(api.document, {
    childList: true,
    subtree: true,
    characterData: true,
  });
  const callbacks = new Map();
  const listeners = new Map();
  let id = 0;
  api.isTauri = true;
  api.__perfCalls = {};
  const profileId = "11111111-1111-4111-8111-111111111111";
  const now = new Date().toISOString();
  const nodes = Array.from({ length: 2000 }, (_, i) => ({
    name: `Node ${String(i).padStart(5, "0")}`,
    proxy_type: "ss",
    delay_ms: i % 100,
    availability: "available",
  }));
  const entries = Array.from({ length: 2000 }, (_, i) => ({
    session_id: "session",
    sequence: i,
    observed_at: now,
    level: "info",
    message: `message-${String(i).padStart(5, "0")}`,
  }));
  const connectionSnapshot = {
    session_id: "session",
    sequence: 1,
    observed_at: now,
    total_count: 2000,
    visible_count: 2000,
    truncated: false,
    connections: nodes.map((node, i) => ({
      id: String(i),
      session_id: "session",
      started_at: now,
      network: "tcp",
      inbound_type: "mixed",
      source: "127.0.0.1",
      destination: `host-${String(i).padStart(5, "0")}.example`,
      host: null,
      process_name: "fixture",
      rule: "MATCH",
      rule_payload: null,
      route_decision: "proxy",
      outbound: node.name,
      chains: [node.name],
      upload_bytes: i,
      download_bytes: i,
    })),
  };
  const data = {
    get_window_visibility: true,
    get_app_settings: {
      version: 1,
      theme: "dark",
      language: "en",
      start_core_on_launch: false,
      close_to_tray: true,
    },
    get_core_status: {
      phase: "running",
      last_error: null,
      restart_attempts: 0,
    },
    get_network_status: {
      routing_policy: "smart",
      effective_core_mode: "rule",
      global_proxy_available: true,
      allow_lan: false,
      bypass: [],
      system_proxy: { state: "managed", enabled: true },
    },
    get_tun_status: {
      component: "ready",
      phase: "disabled",
      service_version: "0.1.0-21",
      protocol_version: 1,
      strict_route: false,
      fallback_to_system_proxy: true,
      core_owner: "local",
      last_healthy_at: null,
      recovery_attempts: 0,
      routing_assets_version: "fixture",
    },
    get_app_info: {
      name: "clashT",
      version: "0.1.0-21",
      core_installed: true,
      core_version: "fixture",
      system: {
        name: "windows",
        version: "Windows 11",
        architecture: "x86_64",
      },
      controller_secret_ready: true,
    },
    list_profiles: [
      {
        id: profileId,
        name: "Performance fixture",
        is_active: true,
        status: "ready",
        source_kind: "local",
        proxy_count: 2000,
      },
    ],
    get_proxy_catalog: {
      profile_id: profileId,
      source: "controller",
      core_running: true,
      fetched_at: now,
      groups: [
        {
          name: "GLOBAL",
          kind: "select",
          current: nodes[0].name,
          selectable: true,
          nodes,
        },
      ],
    },
    get_chain_definitions: { revision: 1, definitions: [], candidates: [] },
    get_monitoring_status: {
      traffic: "live",
      connections: "live",
      core_logs: "live",
    },
    get_traffic_snapshot: Array.from({ length: 600 }, (_, i) => ({
      session_id: "session",
      sequence: i,
      observed_at: new Date(Date.now() - (599 - i) * 1000).toISOString(),
      upload_bytes_per_second: 100,
      download_bytes_per_second: 200,
      upload_total_bytes: 1000,
      download_total_bytes: 2000,
    })),
    get_connection_snapshot: connectionSnapshot,
    get_core_log_snapshot: entries,
    get_application_resource_snapshot: {
      observed_at: now,
      cpu_percent: 1,
      memory_percent: 1,
    },
    "plugin:updater|check": null,
  };
  api.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: (_event, eventId) => listeners.delete(eventId),
  };
  api.__TAURI_INTERNALS__ = {
    transformCallback: (callback) => {
      callbacks.set(++id, callback);
      return id;
    },
    unregisterCallback: (callbackId) => callbacks.delete(callbackId),
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { label: "main" },
    },
    invoke: async (command, args) => {
      api.__perfCalls[command] = (api.__perfCalls[command] ?? 0) + 1;
      if (command === "plugin:event|listen") {
        listeners.set(++id, args);
        return id;
      }
      if (command === "start_monitoring") return { consumer_id: String(++id) };
      return data[command];
    },
  };
  api.__perfEmit = (event, payload) => {
    for (const args of listeners.values())
      if (args.event === event)
        callbacks.get(args.handler)?.({ event, id: args.handler, payload });
  };
}

async function serve(directory) {
  const root = resolve(directory);
  const server = createServer(async (request, response) => {
    const path = resolve(
      root,
      `.${new URL(request.url, "http://localhost").pathname === "/" ? "/index.html" : new URL(request.url, "http://localhost").pathname}`,
    );
    if (!path.startsWith(`${root}${sep}`)) {
      response.writeHead(403).end();
      return;
    }
    try {
      const body = await readFile(path);
      response.setHeader(
        "Content-Type",
        { ".js": "text/javascript", ".css": "text/css", ".html": "text/html" }[
          extname(path)
        ] ?? "application/octet-stream",
      );
      response.end(body);
    } catch {
      response.writeHead(404).end();
    }
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  return { server, url: `http://127.0.0.1:${server.address().port}` };
}

function statistics(samples) {
  const sorted = samples.slice().sort((a, b) => a - b);
  return {
    median_ms: (sorted[4] + sorted[5]) / 2,
    p95_ms: sorted[Math.ceil(sorted.length * 0.95) - 1],
    samples_ms: samples,
  };
}
const browser = await chromium.launch({ channel: "msedge", headless: true });
const results = {};
try {
  for (const [name, directory] of [
    ["before", values.baseline],
    ["after", values.candidate],
  ]) {
    const { server, url } = await serve(directory);
    const timings = {
      startup: [],
      proxies: [],
      connections: [],
      logs: [],
      proxy_search: [],
      connection_search: [],
      log_search: [],
    };
    try {
      for (let run = 0; run < 10; run++) {
        const context = await browser.newContext({
          viewport: { width: 1440, height: 900 },
        });
        await context.addInitScript(fixture);
        const page = await context.newPage();
        const errors = [];
        page.on("pageerror", (error) => errors.push(error.message));
        await page.goto(url);
        await page
          .locator(".summary-proxy strong")
          .filter({ hasText: "Node 00000" })
          .waitFor();
        await page.waitForFunction(
          () => globalThis.__dashboardReady !== undefined,
        );
        timings.startup.push(
          await page.evaluate(() => globalThis.__dashboardReady),
        );
        const links = await page
          .locator(".sidebar a")
          .evaluateAll((elements) =>
            elements.map((element) => element.getAttribute("href")),
          );
        if (!links.includes("#/proxies"))
          throw new Error(`Unexpected navigation: ${links}`);
        for (const [route, selector, input, search, searchSelector] of [
          [
            "proxies",
            ".node-row",
            ".proxy-search input",
            "Node 01999",
            ".node-row",
          ],
          [
            "connections",
            ".connection-table tbody tr",
            ".connection-toolbar input",
            "host-01999",
            ".connection-table tbody tr",
          ],
          [
            "logs",
            ".log-row",
            ".log-toolbar input",
            "message-01999",
            ".log-row",
          ],
        ]) {
          await page.locator(`.sidebar a[href="#/${route}"]`).click();
          await page.locator(selector).first().waitFor();
          timings[route].push(
            await page.evaluate(async () => {
              await new Promise((done) =>
                globalThis.requestAnimationFrame(() =>
                  globalThis.requestAnimationFrame(done),
                ),
              );
              return (
                globalThis.performance.now() -
                globalThis.performance.getEntriesByName("route-start").at(-1)
                  .startTime
              );
            }),
          );
          if (
            route === "proxies" &&
            (await page.locator(selector).count()) !== 2000
          )
            throw new Error("Missing node fixture rows");
          if (route === "logs") {
            await page.evaluate(() => {
              let sequence = 2000;
              globalThis.__logTimer = globalThis.setInterval(() => {
                const entries = Array.from({ length: 10 }, () => ({
                  session_id: "session",
                  sequence: sequence++,
                  observed_at: new Date().toISOString(),
                  level: "info",
                  message: "continuous-log",
                }));
                globalThis.__perfEmit("monitoring://core-log-batch", {
                  session_id: "session",
                  first_sequence: entries[0].sequence,
                  last_sequence: entries.at(-1).sequence,
                  entries,
                  dropped_since_last_batch: 0,
                });
              }, 50);
            });
          }
          await page.evaluate(() =>
            globalThis.performance.mark("search-start"),
          );
          await page.locator(input).fill(search);
          await page.waitForFunction(
            (selector) =>
              globalThis.document.querySelectorAll(selector).length === 1,
            searchSelector,
          );
          timings[
            `${route === "proxies" ? "proxy" : route === "connections" ? "connection" : "log"}_search`
          ].push(
            await page.evaluate(async () => {
              await new Promise((done) =>
                globalThis.requestAnimationFrame(() =>
                  globalThis.requestAnimationFrame(done),
                ),
              );
              return (
                globalThis.performance.now() -
                globalThis.performance.getEntriesByName("search-start").at(-1)
                  .startTime
              );
            }),
          );
          if (route === "logs")
            await page.evaluate(() =>
              globalThis.clearInterval(globalThis.__logTimer),
            );
          if (run === 9)
            await page.screenshot({
              path: resolve(values.output, `${name}-${route}.png`),
            });
        }
        if (errors.length) throw new Error(errors.join("\n"));
        if (run === 9)
          results[`${name}_calls`] = await page.evaluate(
            () => globalThis.__perfCalls,
          );
        await context.close();
      }
      results[name] = Object.fromEntries(
        Object.entries(timings).map(([key, samples]) => [
          key,
          statistics(samples),
        ]),
      );
    } finally {
      await new Promise((done) => server.close(done));
    }
  }
} finally {
  await browser.close();
}
await writeFile(
  resolve(values.output, "browser-results.json"),
  `${JSON.stringify(results, null, 2)}\n`,
);
log(JSON.stringify(results, null, 2));
