import init, { mount_file, save_session, start_editor } from "./pkg/level_editor.js";
import * as audio from "./audio.js";
import * as files from "./files.js";
import * as jobs from "./jobs.js";
import * as storage from "./storage.js";
import * as updates from "./updates.js";

let songs = null;
let reopening = false;

// What the editor asks from the page. The Rust side is in
// crates/editor_platform/src/web.rs and crates/editor_audio/src/web_engine.rs.
globalThis.EditorHost = {
  storeFile: storage.store,
  forgetFile: storage.forget,
  storageError: storage.takeFailure,
  requestSongs(project) {
    songs = null;
    storage.songsOf(project).then(
      (found) => (songs = found),
      (error) => {
        console.error(error);
        songs = [];
      },
    );
  },
  takeSongs() {
    const found = songs;
    songs = null;
    return found;
  },
  startJob: jobs.start,
  startUpload: jobs.upload,
  takeResult: jobs.take,
  cancel: jobs.cancel,
  pickFiles: files.pick,
  takePicked: files.takePicked,
  deliverFile: files.deliver,
  isTouch: files.isTouch,
  checkUpdates,
  audioOpen: audio.open,
  audioStem: audio.stem,
  audioRelease: audio.release,
  audioMix: audio.mix,
  audioClicks: audio.clicks,
  audioTransport: audio.transport,
  audioClock: audio.clock,
  crashed(message) {
    console.error(message);
    // Drawing without graphics also fails, and the page is about to reopen.
    if (reopening || graphicsLost()) {
      reopen();
      return;
    }
    files.sheet(
      `El editor se ha detenido por un error. Al recargar vuelve la última copia guardada. (${message.slice(0, 160)})`,
      [["Recargar", () => location.reload(), true]],
    );
  },
};

const canvas = document.querySelector("#editor");

function graphicsLost() {
  return (canvas.getContext("webgl2") ?? canvas.getContext("webgl"))?.isContextLost() ?? false;
}

/**
 * Saves and loads the page again. iOS may take the graphics away from a page in
 * the background for good, and a new version needs a new page.
 */
async function reopen(message = "Recuperando tu sesión…") {
  if (reopening) return;
  reopening = true;
  try {
    save_session();
  } catch (error) {
    console.error(error);
  }
  document.querySelector("#progress").textContent = message;
  document.querySelector("#loading").hidden = false;
  await storage.flush(3000);
  // A hidden page would lose its graphics again.
  if (document.visibilityState === "hidden") {
    await new Promise((resolve) =>
      document.addEventListener("visibilitychange", resolve, { once: true }),
    );
  }
  location.reload();
}

const updating = () => reopen("Actualizando el editor…");

function offerUpdate() {
  document.querySelector("#update").hidden = false;
}

document.querySelector("#update-now").onclick = () => {
  document.querySelector("#update").hidden = true;
  updates.apply();
};
document.querySelector("#update-later").onclick = () => {
  document.querySelector("#update").hidden = true;
};

async function checkUpdates() {
  const version = updates.VERSION.slice(0, 8);
  const note = document.querySelector("#checking");
  note.hidden = false;
  const result = await updates.checkNow();
  note.hidden = true;
  if (result === "ready") {
    offerUpdate();
    return;
  }
  const messages = {
    current: `Tienes la última versión (${version}).`,
    failed: `No se pudo comprobar si hay una versión nueva. Revisa tu conexión. Tienes la ${version}.`,
    unavailable: "Este navegador no guarda el editor: al recargar la página siempre abre la última versión.",
  };
  files.sheet(messages[result], [["Entendido", null, true]]);
}

function followKeyboard() {
  const viewport = globalThis.visualViewport;
  if (!viewport) return;
  const update = () => {
    const covered = innerHeight - viewport.height - viewport.offsetTop;
    // Smaller differences are the browser's own bars.
    const height = covered > 120 ? covered : 0;
    document.documentElement.style.setProperty("--keyboard", `${height}px`);
  };
  viewport.addEventListener("resize", update);
  viewport.addEventListener("scroll", update);
}

async function compile() {
  const url = new URL("pkg/level_editor_bg.wasm", import.meta.url);
  try {
    return await WebAssembly.compileStreaming(fetch(url));
  } catch {
    // Servers that send another content type.
    return WebAssembly.compile(await (await fetch(url)).arrayBuffer());
  }
}

async function start() {
  const progress = document.querySelector("#progress");
  // Nothing is open yet, so a version that was waiting can start right away.
  const changing = updates.begin(offerUpdate, updating).catch((error) => {
    console.error(error);
    return false;
  });
  const limit = new Promise((resolve) => setTimeout(resolve, 2000, false));
  if (await Promise.race([changing, limit])) {
    progress.textContent = "Actualizando el editor…";
    return;
  }
  const program = await compile();
  jobs.useProgram(program);
  await init({ module_or_path: program });
  progress.textContent = "Abriendo tus proyectos…";
  try {
    await storage.restore(mount_file);
  } catch (error) {
    console.error(error);
    // Starting empty would soon replace the level that could not be read.
    await new Promise((resolve) =>
      files.sheet(`No se pudieron abrir tus proyectos guardados. Siguen en el dispositivo. (${error})`, [
        ["Reintentar", () => location.reload(), true],
        ["Seguir sin ellos", resolve],
      ]),
    );
  }
  await start_editor(canvas);
  document.querySelector("#loading").hidden = true;

  // Without this, Safari may delete sites that are not used for a week.
  navigator.storage?.persist?.().catch(() => {});
  for (const event of ["pointerup", "touchend", "keydown"]) {
    addEventListener(event, audio.wake, { capture: true, passive: true });
  }
  canvas.addEventListener("webglcontextlost", () => reopen());
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") {
      if (!reopening) save_session();
      return;
    }
    // The old connection may be dead without saying so.
    storage.reconnect();
    updates.checkSometimes();
    if (graphicsLost()) reopen();
  });
  addEventListener("pagehide", save_session);
  followKeyboard();
}

start().catch((error) => {
  console.error(error);
  document.querySelector("#progress").textContent =
    "No se pudo abrir el editor. Necesita iOS 16.4 o posterior, o un navegador actualizado.";
});
