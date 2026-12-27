"use strict";

const assert = require("node:assert");
const test = require("node:test");
const { sign } = require("../homebridge-sleep-manager");
const example = require("./fixtures/signature.json");

test("signs requests as the service does", () => {
  const { api_key, timestamp, id, method, path, body, header } = example;
  assert.strictEqual(sign(api_key, timestamp, id, method, path, body), header);
});
