// Os casos do `titan_runtime::html` (Rust, src/lib.rs), com o mesmo
// resultado: o render dos templates (T136) é o mesmo código nos dois alvos.

import assert from "node:assert/strict";
import { test } from "node:test";

import { titan_html, titan_junta, titan_opcional, titan_url } from "../js/nucleo.js";

test("titan_html escapa os cinco caracteres", () => {
  assert.equal(
    titan_html("<a href=\"x\">'&'</a> ç"),
    "&lt;a href=&quot;x&quot;&gt;&#39;&amp;&#39;&lt;/a&gt; ç",
  );
});

test("titan_url bloqueia os esquemas perigosos", () => {
  for (const ruim of ["javascript:alert(1)", " JavaScript:x", "java\tscript:x", "\u0001vbscript:x", "data:text/html,x"]) {
    assert.equal(titan_url(ruim), "#", ruim);
  }
  for (const bom of ["/a/b?c=javascript:x", "https://x.com", "mailto:a@b.c", "#topo", "a:b/c", "rel/javascript:x"]) {
    assert.equal(titan_url(bom), bom);
  }
});

test("titan_opcional não escreve nada do nil", () => {
  assert.equal(titan_opcional(undefined, String), "");
  assert.equal(titan_opcional(null, String), "");
  assert.equal(titan_opcional(0, String), "0");
  assert.equal(titan_opcional("", (v) => v), "");
});

test("titan_junta concatena", () => {
  assert.equal(titan_junta(["<p>", "x", "</p>"]), "<p>x</p>");
});
