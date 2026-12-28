import assert from "node:assert/strict";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { performance } from "node:perf_hooks";

const [binary, sdkPrefix, model, runtime] = process.argv.slice(2);
assert(binary && sdkPrefix && Boolean(model) === Boolean(runtime),
  "Usage: node scripts/test-mcp-sdk.mjs CCP SDK_PREFIX [MODEL_DIR RUNTIME]");
const sdk = createRequire(join(resolve(sdkPrefix), "package.json"));
const { Client } = sdk("@modelcontextprotocol/sdk/client/index.js");
const { StdioClientTransport } = sdk("@modelcontextprotocol/sdk/client/stdio.js");

const fixture = await mkdtemp(join(tmpdir(), "ccp-mcp-sdk-"));
const project = join(fixture, "project");
const cache = join(fixture, "index");
const client = new Client({ name: "ccp-sdk-smoke", version: "1.0.0" });

try {
  await Promise.all([mkdir(project), mkdir(cache)]);
  await writeFile(join(project, "math.rs"),
    "/// Compute the remainder for the input value.\npub fn remainder(value: u32) -> u32 { value % 3 }\n");
  const args = ["mcp", "--root", project, "--index-dir", cache, "--allow-index"];
  if (model) args.push("--model-dir", resolve(model), "--runtime", resolve(runtime));
  await client.connect(new StdioClientTransport({ command: resolve(binary), args, stderr: "inherit" }));
  const { tools } = await client.listTools();
  assert.deepEqual(tools.map(({ name }) => name).sort(), [
    "index_repository", "index_status", "read_file", "read_snapshot",
    "repository_stats", "repository_structure", "reverse_tree",
    "search_hybrid", "search_lexical", "search_semantic", "search_snapshot",
    "snapshot", "validate_tree",
  ]);

  async function call(name, args) {
    const started = performance.now();
    const result = await client.callTool({ name, arguments: args });
    assert(!result.isError, JSON.stringify(result));
    assert.equal(result.structuredContent.schema_version, 1);
    console.log(`${name} ${Math.round(performance.now() - started)} ms, ${Buffer.byteLength(JSON.stringify(result))} bytes`);
    return result.structuredContent.data;
  }

  const { artifact } = await call("snapshot", { format: "json" });
  const page = await call("read_snapshot", { artifact_id: artifact.artifact_id, max_bytes: 64 });
  assert.equal(page.next_offset, 64);
  const { matches } = await call("search_snapshot", { artifact_id: artifact.artifact_id, literal: "fn remainder" });
  assert(matches.length > 0);
  await call("index_repository", { embeddings: Boolean(model) });
  const { results } = await call("search_lexical", { query: "remainder" });
  assert.equal(results[0].path, "math.rs");
  const { text } = await call("read_file", {
    path: results[0].path,
    start_line: results[0].start_line,
    end_line: results[0].end_line,
  });
  assert.equal(text, results[0].excerpt);
  if (model) {
    const status = await call("index_status", {});
    assert.equal(status.hybrid_configured, true);
    const semantic = await call("search_semantic", { query: "compute a remainder" });
    assert.equal(semantic.results[0].semantic_rank, 1);
    const hybrid = await call("search_hybrid", { query: "remainder" });
    assert.equal(hybrid.results[0].lexical_rank, 1);
    assert.equal(hybrid.results[0].semantic_rank, 1);
  }
} finally {
  await client.close();
  await rm(fixture, { recursive: true, force: true });
}
