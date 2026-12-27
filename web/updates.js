// Finds new versions of the editor and changes to them. sw.js downloads each
// one in the background; it waits there until this page asks for it.
export const VERSION = "__VERSION__";
const EVERY_MS = 30 * 60 * 1000;

let registration;
let checked = 0;
let offer = () => {};

/** Resolves with the worker once it is ready to take over, or null if it failed. */
export function ready(worker) {
  return new Promise((resolve) => {
    const look = () => {
      if (worker.state === "installed") resolve(worker);
      else if (worker.state !== "installing") resolve(null);
    };
    worker.addEventListener("statechange", look);
    look();
  });
}

/** Without a controller this is the first visit: there is nothing to replace. */
async function announce(worker) {
  if (navigator.serviceWorker.controller && (await ready(worker))) offer();
}

/**
 * `onOffer` runs when a version is ready, `onChange` when it has taken over.
 * Resolves true when one was already waiting, so the page is about to reload.
 */
export async function begin(onOffer, onChange) {
  if (!("serviceWorker" in navigator) || location.hostname === "localhost") return false;
  const container = navigator.serviceWorker;
  offer = onOffer;
  if (container.controller) container.addEventListener("controllerchange", onChange);
  registration = await container.register("sw.js", { updateViaCache: "none" });
  checked = Date.now();
  if (registration.waiting && container.controller) {
    apply();
    return true;
  }
  if (registration.installing) announce(registration.installing);
  registration.addEventListener("updatefound", () => announce(registration.installing));
  return false;
}

export function apply() {
  registration?.waiting?.postMessage("activate");
}

/** Called often; asks the server only from time to time. */
export function checkSometimes() {
  if (!registration || Date.now() - checked < EVERY_MS) return;
  checked = Date.now();
  registration.update().catch(() => {});
}

/** Returns "ready", "current", "failed" or "unavailable". */
export async function checkNow() {
  if (!registration) return "unavailable";
  try {
    await registration.update();
  } catch {
    return "failed";
  }
  checked = Date.now();
  if (registration.installing && !(await ready(registration.installing))) return "failed";
  return registration.waiting ? "ready" : "current";
}
