import { openUrl as open } from "@tauri-apps/plugin-opener";
import {tr} from "./language.ts";

// Open only ordinary web links received from a feed or an imported record.
// File selection and revealing an existing download use dedicated native calls.
export function externalAddress(input:string) {
  try {
    if (/[\x00-\x1f\x7f]/.test(input)) return null;
    const u = new URL(input);
    if (!["https:", "http:"].includes(u.protocol) || !u.hostname || u.username || u.password) return null;
    return u.href;
  } catch { return null; }
}

export async function openUrl(input:string) {
  const url = externalAddress(input);
  if (!url) throw new Error(tr("无法打开这个链接，请检查原站地址。"));
  await open(url);
}
