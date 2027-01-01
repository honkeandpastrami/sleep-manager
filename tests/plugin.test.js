"use strict";

const assert = require("node:assert");
const { EventEmitter, once } = require("node:events");
const http = require("node:http");
const test = require("node:test");
const plugin = require("../homebridge-sleep-manager");
const example = require("./fixtures/signature.json");

test("signs requests as the service does", () => {
  const { api_key, timestamp, id, method, path, body, header } = example;
  assert.strictEqual(plugin.sign(api_key, timestamp, id, method, path, body), header);
});

/** Stands in for Homebridge's services and their characteristics. */
class FakeService {
  characteristics = {};
  setCharacteristic() { return this; }
  addCharacteristic(name) { return this.getCharacteristic(name); }
  getCharacteristic(name) {
    return this.characteristics[name] ??= {
      onGet(handler) { this.get = handler; return this; },
      onSet(handler) { this.set = handler; return this; },
      updateValue(value) { this.shown = value; },
    };
  }
}

/** A switch and its waker. The waker answers only when the test says so. */
async function start(t) {
  const requests = new EventEmitter();
  const server = http.createServer((request, response) => {
    requests.emit(request.url, (body, status = 200) => {
      response.writeHead(status).end(JSON.stringify(body));
    });
  });
  await once(server.listen(0, "127.0.0.1"), "listening");

  const log = new EventEmitter();
  const logger = {};
  for (const level of ["debug", "info", "warn", "error"]) {
    logger[level] = (text) => log.emit(level, text);
  }
  let Switch;
  plugin({
    hap: {
      Service: { AccessoryInformation: FakeService, Switch: FakeService },
      Characteristic: { On: "On", StatusFault: { NO_FAULT: 0, GENERAL_FAULT: 1 } },
    },
    registerAccessory: (_, accessory) => { Switch = accessory; },
  });
  const firstPoll = once(requests, "/waker/status");
  const accessory = new Switch(logger, {
    name: "sleeper", waker_url: `http://127.0.0.1:${server.address().port}`, api_key: "test-key",
  });
  t.after(() => {
    clearInterval(accessory._pollTimer);
    server.closeAllConnections();
    server.close();
  });
  const [answer] = await firstPoll;
  const logged = once(log, "info");
  answer({ state: "OFF" });
  await logged;
  return { on: accessory.getServices()[1].getCharacteristic("On"), requests, log };
}

test("a suspend that can't reach the sleeper doesn't hold HomeKit up, and is logged", async (t) => {
  const { on, requests, log } = await start(t);
  const asked = once(requests, "/waker/suspend");
  // Returns before the waker answers.
  assert.strictEqual(on.set(false), undefined);
  assert.strictEqual(on.get(), false);

  const [answer] = await asked;
  const warned = once(log, "warn");
  answer({ op: "suspend", sleeper_status: "down", error: "Not reachable", details: "Timed out" });
  assert.deepStrictEqual(await warned, ["The suspend failed: Not reachable (Timed out)"]);
});

test("a wake without a heartbeat is logged as failed", async (t) => {
  const { on, requests, log } = await start(t);
  const asked = once(requests, "/waker/wake");
  const polled = once(requests, "/waker/status");
  on.set(true);
  assert.strictEqual(on.get(), true);
  (await asked)[0]({ op: "wake", state: "WAKING" });

  const warned = once(log, "warn");
  (await polled)[0]({ state: "FAILED" });
  assert.match((await warned)[0], /^FAILED: no heartbeat/);
  assert.strictEqual(on.get(), false);
});

test("the switch goes back when the waker refuses", async (t) => {
  const { on, requests, log } = await start(t);
  const asked = once(requests, "/waker/wake");
  on.set(true);
  const failed = once(log, "error");
  (await asked)[0]({}, 500);
  assert.deepStrictEqual(await failed, ["/waker/wake failed: HTTP 500"]);
  assert.strictEqual(on.get(), false);
  assert.strictEqual(on.shown, false);
});
