import init, { mount_file, save_session, start_editor } from "./pkg/level_editor.js";
import * as audio from "./audio.js";
import * as files from "./files.js";
import * as jobs from "./jobs.js";
import * as storage from "./storage.js";

let songs = null;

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
  audioOpen: audio.open,
  audioStem: audio.stem,
  audioRelease: audio.release,
  audioMix: audio.mix,
  audioClicks: audio.clicks,
  audioTransport: audio.transport,
  audioClock: audio.clock,
  crashed(message) {
    console.error(message);
    files.sheet("El editor se ha detenido por un error. Al recargar vuelve la última copia guardada.", [
      ["Recargar", () => location.reload(), true],
    ]);
  },
};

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
  const program = await compile();
  jobs.useProgram(program);
  await init({ module_or_path: program });
  progress.textContent = "Abriendo tus proyectos…";
  try {
    await storage.restore(mount_file);
  } catch (error) {
    // Private browsing may refuse storage; editing and exporting still work.
    console.error(error);
    files.sheet("Este navegador no deja guardar datos. Exporta tu trabajo antes de cerrar.", [
      ["Entendido", null, true],
    ]);
  }
  await start_editor(document.querySelector("#editor"));
  document.querySelector("#loading").hidden = true;

  // Without this, Safari may delete sites that are not used for a week.
  navigator.storage?.persist?.().catch(() => {});
  for (const event of ["pointerup", "touchend", "keydown"]) {
    addEventListener(event, audio.wake, { capture: true, passive: true });
  }
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") save_session();
  });
  addEventListener("pagehide", save_session);
  followKeyboard();
}

start().catch((error) => {
  console.error(error);
  document.querySelector("#progress").textContent =
    "No se pudo abrir el editor. Necesita iOS 16.4 o posterior, o un navegador actualizado.";
});

if ("serviceWorker" in navigator && location.hostname !== "localhost") {
  navigator.serviceWorker.register("sw.js").catch(console.error);
}
