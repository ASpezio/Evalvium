// Migrated call sites share the same adapter for Tauri and HTTP.
/** @typedef {import("./ipc.mjs").Transport} Transport */
import {call} from "./ipc.mjs";

/** @param {Transport} send */
export function appInfo(send) { return call(send, "app_info", {}); }

/** @param {Transport} send @param {import("./ipc.mjs").SaveText} options */
export function saveText(send, options) { return call(send, "save_text", options); }

/** @param {Transport} send @param {import("./ipc.mjs").WorkImage} options */
export function workImage(send, options) { return call(send, "work_image", options); }

/** @param {Transport} send @param {import("./ipc.mjs").OpenPath} options */
export function openPath(send, options) { return call(send, "open_path", options); }

/** @param {Transport} send @param {import("./ipc.mjs").OfficeView} options */
export function officeView(send, options) { return call(send, "office_reference_view", options); }
