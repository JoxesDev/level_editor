// Keeps the editor's persistent files in IndexedDB. The editor works on its
// own copy in memory and reports every change here.
//
// iOS freezes pages without warning, sometimes in the middle of a write, and
// the database may never answer again. So every request has a time limit, and
// the open level is also kept in localStorage, which is written at once.
const DATABASE = "beat-editor";
const LIMIT_MS = 6000;
const SESSION = ["/data/recovery.beatproj", "/data/session.txt"];
const BACKUP = "session-backup";
const FILES = "files";

let connection;

function connect() {
  connection ??= new Promise((resolve, reject) => {
    const request = indexedDB.open(DATABASE, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(FILES);
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const database = request.result;
      // Safari drops the connection of pages left in the background.
      database.onclose = () => (connection = undefined);
      database.onversionchange = () => database.close();
      resolve(database);
    };
  }).catch((error) => {
    connection = undefined;
    throw error;
  });
  return connection;
}

/** Rejects when `promise` does not settle in time. */
export function within(ms, promise) {
  let timer;
  const limit = new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error("La base de datos no responde")), ms);
  });
  return Promise.race([promise, limit]).finally(() => clearTimeout(timer));
}

async function attempt(mode, run) {
  const database = await connect();
  return new Promise((resolve, reject) => {
    const transaction = database.transaction(FILES, mode);
    const request = run(transaction.objectStore(FILES));
    transaction.oncomplete = () => resolve(request.result);
    transaction.onabort = () => reject(transaction.error ?? request.error);
  });
}

/** The next request opens a new connection. */
export function reconnect() {
  connection?.then((database) => database.close()).catch(() => {});
  connection = undefined;
}

async function withFiles(mode, run) {
  for (let tries = 1; ; tries++) {
    try {
      return await within(LIMIT_MS, attempt(mode, run));
    } catch (error) {
      if (error?.name === "QuotaExceededError" || tries === 3) throw error;
      console.warn("base de datos", error);
      reconnect();
    }
  }
}

// One change after another, so that the last write of a file always wins.
let queue = Promise.resolve();
let failure = null;

function change(run) {
  queue = queue
    .then(() => withFiles("readwrite", run))
    .catch((error) => {
      console.error(error);
      failure =
        error?.name === "QuotaExceededError"
          ? "No queda espacio en el dispositivo: los últimos cambios no se han guardado. Exporta un ZIP."
          : "El navegador no pudo guardar los últimos cambios. Exporta un ZIP para no perderlos.";
    });
}

const backup = {};

function keepBackup(path, file) {
  backup[path] = { text: new TextDecoder().decode(file.bytes), modified: file.modified };
  try {
    localStorage.setItem(BACKUP, JSON.stringify(backup));
  } catch {
    // Too large for localStorage: an old copy would be worse than none.
    localStorage.removeItem(BACKUP);
  }
}

/** The copies in `text` that are newer than the stored files. */
export function newerBackup(text, stored) {
  let copies;
  try {
    copies = JSON.parse(text ?? "{}");
  } catch {
    return [];
  }
  return SESSION.filter((path) => copies[path]?.modified > (stored.get(path) ?? 0)).map((path) => [
    path,
    new TextEncoder().encode(copies[path].text),
    copies[path].modified,
  ]);
}

/** Resolves when everything sent so far is stored, or after `ms`. */
export function flush(ms) {
  return within(ms, queue).catch(() => {});
}

export function store(path, bytes) {
  const file = { bytes, modified: Date.now() };
  if (SESSION.includes(path)) keepBackup(path, file);
  change((files) => files.put(file, path));
}

export function forget(path) {
  change((files) => files.delete(path));
}

export function takeFailure() {
  const message = failure ?? undefined;
  failure = null;
  return message;
}

/** Song folders named in the given projects. */
export function songsIn(texts) {
  const found = new Set();
  for (const text of texts) {
    for (const [folder] of text.matchAll(/\/songs\/[^/"\\]+/g)) found.add(`${folder}/`);
  }
  return found;
}

/** Splits the stored paths; `current` is what the last session had open. */
export function classify(paths, projects, current) {
  const used = songsIn(projects);
  const open = songsIn(current);
  const result = { load: [], unused: [] };
  for (const path of paths) {
    if (!path.startsWith("/songs/")) continue;
    const folder = path.split("/").slice(0, 3).join("/") + "/";
    if (open.has(folder)) result.load.push(path);
    else if (!used.has(folder)) result.unused.push(path);
  }
  return result;
}

async function read(paths, mount) {
  for (const path of paths) {
    const file = await withFiles("readonly", (files) => files.get(path));
    if (file) mount(path, file.bytes, file.modified);
  }
}

/**
 * Loads projects, settings and the song that was open. The media of the other
 * projects stays on disk: a phone could not hold every song in memory.
 */
export async function restore(mount) {
  await queue;
  const paths = await withFiles("readonly", (files) => files.getAllKeys());
  const texts = { projects: [], current: [] };
  const small = new Map();
  await read(
    paths.filter((path) => !path.startsWith("/songs/")),
    (path, bytes, modified) => small.set(path, { bytes, modified }),
  );
  const times = new Map([...small].map(([path, file]) => [path, file.modified]));
  for (const [path, bytes, modified] of newerBackup(localStorage.getItem(BACKUP), times)) {
    small.set(path, { bytes, modified });
  }
  for (const [path, { bytes, modified }] of small) {
    mount(path, bytes, modified);
    if (SESSION.includes(path)) keepBackup(path, { bytes, modified });
    if (path.endsWith(".beatproj")) {
      const list = path.startsWith("/projects/") ? texts.projects : texts.current;
      list.push(new TextDecoder().decode(bytes));
    }
  }
  const { load, unused } = classify(paths, texts.projects, texts.current);
  await read(load, mount);
  unused.forEach(forget);
}

/** Media used by one project, as `[path, bytes, modified]`. */
export async function songsOf(project) {
  await queue;
  const folders = songsIn([project]);
  const paths = await withFiles("readonly", (files) => files.getAllKeys());
  const found = [];
  await read(
    paths.filter((path) => [...folders].some((folder) => path.startsWith(folder))),
    (...file) => found.push(file),
  );
  return found;
}
