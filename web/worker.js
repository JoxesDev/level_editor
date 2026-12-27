import init, { mount_file, run_job } from "./pkg/level_editor.js";

// Workers never store files nor talk to the page.
globalThis.EditorHost = new Proxy({}, { get: () => () => undefined });

onmessage = async ({ data: { program, name, input, files } }) => {
  try {
    await init({ module_or_path: program });
    while (files.length > 0) {
      const [path, bytes] = files.pop();
      mount_file(path, bytes, 0);
    }
    const [text, buffers] = run_job(name, input);
    postMessage(
      { text, buffers },
      buffers.map((list) => list.buffer),
    );
  } catch (error) {
    // The editor's own errors are plain text; anything else is a crash.
    console.error(error);
    const crash = "El análisis falló. Puede faltar memoria en el dispositivo.";
    postMessage({ error: typeof error === "string" ? error : crash });
  }
};
