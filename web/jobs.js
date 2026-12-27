// Long work outside the page's thread. Each job gets a new worker: closing it
// is the only way to give a finished job's memory back to the phone.
const AT_ONCE = 2;

let program;
let nextId = 1;
const waiting = [];
const running = new Map();
const results = new Map();

export function useProgram(compiled) {
  program = compiled;
}

function finish(id, result) {
  running.get(id)?.terminate?.();
  if (running.delete(id)) results.set(id, result);
  startNext();
}

function startNext() {
  while (running.size < AT_ONCE && waiting.length > 0) {
    const { id, name, input, files } = waiting.shift();
    const worker = new Worker(new URL("worker.js", import.meta.url), { type: "module" });
    running.set(id, worker);
    worker.onmessage = ({ data }) => finish(id, data);
    worker.onerror = (event) => {
      console.error(event.message);
      finish(id, { error: "El análisis se interrumpió. Puede faltar memoria en el dispositivo." });
    };
    const transfer = files.map(([, bytes]) => bytes.buffer);
    worker.postMessage({ program, name, input, files }, transfer);
  }
}

export function start(name, input, files) {
  const id = nextId++;
  waiting.push({ id, name, input, files });
  startNext();
  return id;
}

export function upload(url, headers, body) {
  const id = nextId++;
  const controller = new AbortController();
  results.delete(id);
  uploads.set(id, controller);
  fetch(url, { method: "POST", headers: JSON.parse(headers), body, signal: controller.signal })
    .then(async (reply) => ({ text: `${reply.status}\n${await reply.text()}`, buffers: [] }))
    .catch(() => ({ error: "No se pudo enviar el audio. Revisa la conexión." }))
    .then((result) => {
      if (uploads.delete(id)) results.set(id, result);
    });
  return id;
}
const uploads = new Map();

export function take(id) {
  const result = results.get(id) ?? null;
  results.delete(id);
  return result;
}

export function cancel(id) {
  const position = waiting.findIndex((job) => job.id === id);
  if (position >= 0) waiting.splice(position, 1);
  uploads.get(id)?.abort();
  uploads.delete(id);
  results.delete(id);
  const worker = running.get(id);
  if (worker) {
    worker.terminate();
    running.delete(id);
    startNext();
  }
}
