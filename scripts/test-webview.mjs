import assert from "node:assert/strict";
import { test } from "node:test";
import { verifyCode } from "./verify-webview.mjs";

test("older WebViews can read member and game keys without a newer Unicode identifier table", () => {
  assert.throws(() => verifyCode("const x={ワトソン・アメリア:1}"), /WebView|invalid/);
  assert.throws(() => verifyCode("const x={がうる･ぐら:2}"), /WebView|invalid/);
  assert.doesNotThrow(() => verifyCode('let x={"ワトソン・アメリア":"Amelia Watson",白:"White"}'));
  assert.doesNotThrow(() => verifyCode('const x=JSON.parse(\'{"がうる・ぐら":true}\')'));
});
