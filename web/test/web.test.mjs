// node --test web/test/web.test.mjs
import assert from "node:assert/strict";
import { test } from "node:test";
import { ClockOffset, readOffset } from "../audio.js";
import { acceptFor, placeFor } from "../files.js";
import { ready } from "../updates.js";
import { classify, newerBackup, songsIn, within } from "../storage.js";

test("only the open song is loaded and only unnamed songs are dropped", () => {
  const paths = [
    "/data/recovery.beatproj",
    "/projects/a.beatproj",
    "/songs/open/song.mp3",
    "/songs/open/img/fondo.png",
    "/songs/saved/song.mp3",
    "/songs/old/song.mp3",
  ];
  const saved = '{"source_folder":"/songs/saved","audio":"/songs/saved/song.mp3"}';
  const open = '{"source_folder":"/songs/open"}';
  assert.deepEqual(classify(paths, [saved], [open]), {
    load: ["/songs/open/song.mp3", "/songs/open/img/fondo.png"],
    unused: ["/songs/old/song.mp3"],
  });
  assert.deepEqual([...songsIn([saved, open])], ["/songs/saved/", "/songs/open/"]);
});

test("a song is not taken for another whose name starts the same", () => {
  const { unused } = classify(["/songs/ab/song.mp3"], ['"/songs/a"'], []);
  assert.deepEqual(unused, ["/songs/ab/song.mp3"]);
});

test("the clock ignores noisy readings and follows an interruption", () => {
  const clock = new ClockOffset();
  assert.equal(clock.value(), undefined);
  for (let i = 0; i < 40; i++) clock.add(10 + (i % 2 ? 0.004 : -0.004));
  clock.add(10.05);
  assert.ok(Math.abs(clock.value() - 10) < 0.005);
  clock.add(14);
  assert.equal(clock.value(), 14);
});

test("the output timestamp is used only when it makes sense", () => {
  const context = { currentTime: 5, outputLatency: 0.03 };
  assert.equal(readOffset(context, 8).toFixed(3), "3.030");
  context.getOutputTimestamp = () => ({ contextTime: 4.98, performanceTime: 8000 });
  assert.equal(readOffset(context, 8).toFixed(3), "3.020");
  context.getOutputTimestamp = () => ({ contextTime: 0, performanceTime: 0 });
  assert.equal(readOffset(context, 8).toFixed(3), "3.030");
  context.getOutputTimestamp = () => ({ contextTime: 1, performanceTime: 9e6 });
  assert.equal(readOffset(context, 8).toFixed(3), "3.030");
});

test("phones may choose any file unless only images are wanted", () => {
  assert.equal(acceptFor(["chart", "zip"], true), "");
  assert.equal(acceptFor(["chart", "zip"], false), ".chart,.zip");
  assert.equal(acceptFor(["png", "gif"], true), "image/*");
});

test("chosen files stay inside their own folder", () => {
  assert.equal(placeFor("Canción.ZIP", "id"), "/tmp/id/Canción.ZIP");
  assert.equal(placeFor("../../data/x.mp3", "id"), "/songs/id/.._.._data_x.mp3");
});

test("the open level comes back from the newest copy", () => {
  const level = "/data/recovery.beatproj";
  const text = JSON.stringify({ [level]: { text: "nivel", modified: 20 } });
  const [[path, bytes, modified]] = newerBackup(text, new Map([[level, 10]]));
  assert.deepEqual([path, new TextDecoder().decode(bytes), modified], [level, "nivel", 20]);
  assert.equal(newerBackup(text, new Map()).length, 1);
  assert.deepEqual(newerBackup(text, new Map([[level, 20]])), []);
  assert.deepEqual(newerBackup(null, new Map()), []);
  assert.deepEqual(newerBackup("{", new Map()), []);
});

test("a database that never answers is given up", async () => {
  await assert.rejects(within(20, new Promise(() => {})));
  assert.equal(await within(1000, Promise.resolve(3)), 3);
});

test("a version is offered only once it is complete", async () => {
  const worker = (state) => Object.assign(new EventTarget(), { state });
  const change = (item, state) => {
    item.state = state;
    item.dispatchEvent(new Event("statechange"));
  };
  const good = worker("installing");
  const bad = worker("installing");
  const results = Promise.all([ready(good), ready(bad), ready(worker("installed"))]);
  change(good, "installed");
  change(bad, "redundant");
  const [first, second, third] = await results;
  assert.equal(first, good);
  assert.equal(second, null);
  assert.equal(third.state, "installed");
});
