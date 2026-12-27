// Choosing files and handing finished ones to the user.
const picked = new Map();

export function sheet(message, buttons) {
  const layer = document.createElement("div");
  layer.className = "sheet";
  layer.setAttribute("role", "dialog");
  const box = document.createElement("div");
  const text = document.createElement("p");
  text.textContent = message;
  box.append(text);
  for (const [label, action, main] of buttons) {
    const button = document.createElement("button");
    button.textContent = label;
    if (main) button.className = "main";
    button.onclick = () => {
      layer.remove();
      action?.();
    };
    box.append(button);
  }
  layer.append(box);
  document.body.append(layer);
}

export const isTouch = () =>
  navigator.maxTouchPoints > 0 && matchMedia("(pointer: coarse)").matches;

/** iOS greys out the extensions it does not know, so it only gets images. */
export function acceptFor(extensions, touch) {
  const images = ["png", "jpg", "jpeg", "gif", "webp"];
  if (extensions.every((extension) => images.includes(extension))) return "image/*";
  return touch ? "" : extensions.map((extension) => `.${extension}`).join(",");
}

/** Archives are unpacked and dropped; everything else belongs to a song. */
export function placeFor(name, folder) {
  const clean = name.replace(/[/\\:]/g, "_") || "archivo";
  return `${/\.zip$/i.test(clean) ? "/tmp" : "/songs"}/${folder}/${clean}`;
}

export function pick(id, title, extensionList, multiple) {
  const extensions = extensionList.split(",");
  const input = document.createElement("input");
  input.type = "file";
  input.multiple = multiple;
  input.accept = acceptFor(extensions, isTouch());
  input.style.display = "none";
  input.onchange = async () => {
    const files = [...input.files];
    input.remove();
    const matches = (file) => extensions.includes(file.name.split(".").pop().toLowerCase());
    const wrong = files.filter((file) => !matches(file)).map((file) => file.name);
    if (wrong.length > 0) {
      sheet(`Este archivo no sirve aquí: ${wrong.join(", ")}. Formatos: ${extensions.join(", ")}.`, [
        ["Entendido", null, true],
      ]);
    }
    const folder = crypto.randomUUID();
    const list = [];
    try {
      for (const file of files.filter(matches)) {
        list.push([placeFor(file.name, folder), new Uint8Array(await file.arrayBuffer())]);
      }
    } catch (error) {
      console.error(error);
      sheet("No se pudo leer el archivo. Si está en iCloud, espera a que se descargue.", [
        ["Entendido", null, true],
      ]);
      return;
    }
    if (list.length > 0) picked.set(id, list);
  };
  input.oncancel = () => input.remove();
  document.body.append(input);
  // The browser only opens its picker during a tap.
  if (navigator.userActivation?.isActive) {
    input.click();
  } else {
    sheet(title, [
      ["Elegir archivo", () => input.click(), true],
      ["Cancelar", () => input.remove()],
    ]);
  }
}

export function takePicked(id) {
  const files = picked.get(id) ?? null;
  picked.delete(id);
  return files;
}

function download(file) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(file);
  link.download = file.name;
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

export async function deliver(name, bytes) {
  const type = name.endsWith(".zip") ? "application/zip" : "text/plain";
  const file = new File([bytes], name, { type });
  if (!isTouch() || !navigator.canShare?.({ files: [file] })) {
    download(file);
    return;
  }
  const share = () => navigator.share({ files: [file] });
  try {
    await share();
  } catch (error) {
    if (error.name === "AbortError") return;
    // Preparing it took longer than the tap allows: ask for another one.
    sheet(`${name} está listo.`, [
      ["Guardar o compartir", () => share().catch(() => {}), true],
      ["Descargar", () => download(file)],
      ["Cerrar"],
    ]);
  }
}
