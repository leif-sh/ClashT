import assert from "node:assert/strict";
import test from "node:test";
import {
  collectNpmNotices,
  renderNpmNotices,
} from "./generate-npm-notices.mjs";

const valid = {
  packages: {
    "": { name: "clasht", version: "0.1.0-1" },
    "node_modules/z": {
      version: "2.0.0",
      license: "MIT",
      resolved: "https://registry.npmjs.org/z/-/z-2.0.0.tgz",
    },
    "node_modules/a": {
      version: "1.0.0",
      license: "Apache-2.0",
      resolved: "https://registry.npmjs.org/a/-/a-1.0.0.tgz",
    },
  },
};

test("generates sorted deterministic npm notices", () => {
  const notices = collectNpmNotices(valid);
  assert.deepEqual(
    notices.packages.map((entry) => entry.name),
    ["a", "z"],
  );
  assert.match(renderNpmNotices(notices), /a@1\.0\.0 \| Apache-2\.0/);
});

test("rejects missing licenses, unapproved licenses and sources", () => {
  for (const entry of [
    { version: "1.0.0", resolved: "https://registry.npmjs.org/a.tgz" },
    {
      version: "1.0.0",
      license: "UNLICENSED",
      resolved: "https://registry.npmjs.org/a.tgz",
    },
    {
      version: "1.0.0",
      license: "MIT",
      resolved: "https://evil.example/a.tgz",
    },
  ]) {
    assert.throws(() =>
      collectNpmNotices({ packages: { "node_modules/a": entry } }),
    );
  }
});
