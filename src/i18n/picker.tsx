import { useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { ChevronDown, Languages } from "lucide-react";
import {
  activateLanguage, getLanguage, initialLanguage, languages, locale,
  prepareLanguage, subscribeLanguage, supported, tr, type Language,
} from "./language";

export const useLanguage = () => useSyncExternalStore(subscribeLanguage,getLanguage);
const preference = "hb-language";

function setDesktopLanguage(language: Language) {
  return isTauri() ? invoke<void>("set_language", { language }) : Promise.resolve();
}

let startup: Promise<void> = Promise.resolve();
export async function bootLanguage(save=true) {
  const saved = localStorage.getItem(preference);
  const lang = initialLanguage(saved, navigator.language, !!localStorage.getItem("hb-welcome"));
  await prepareLanguage(lang);
  // Remember the first-run system choice before the guide marks this as an existing profile.
  if (save && saved !== lang) {
    try { localStorage.setItem(preference, lang) }
    catch { console.warn("Unable to keep the initial language on this device") }
  }
  activateLanguage(lang);
  if (!save) return;
  startup = setDesktopLanguage(lang).catch(() => {
    // A temporary database failure must still leave the recovery interface usable.
    console.warn("Could not apply the launch language to the desktop menu");
  });
}

export function LanguagePicker({compact = false}: {compact?: boolean}) {
  const selected = useLanguage();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const picker = useRef<HTMLSelectElement>(null);
  const restoreFocus = useRef(false);
  useLayoutEffect(() => {
    if (busy || !restoreFocus.current) return;
    restoreFocus.current = false;
    // Browsers blur a focused select when temporarily disabled. Leave
    // focus alone if the user has already moved to a different control.
    if (document.activeElement === document.body) picker.current?.focus({ preventScroll: true });
  }, [busy]);
  async function change(value: string) {
    if (!supported(value) || busy || value === locale) return;
    restoreFocus.current = document.activeElement === picker.current;
    setBusy(true); setFailed(false);
    const previous = locale;
    try {
      await Promise.all([startup,prepareLanguage(value)]);
      localStorage.setItem(preference, value);
      try { await setDesktopLanguage(value) }
      catch (error) {
        localStorage.setItem(preference, previous);
        throw error;
      }
      activateLanguage(value);
    } catch { setFailed(true) }
    finally { setBusy(false) }
  }
  return <div className="locale-setting">
    <label className="option-row">
      <span><span className="locale-label"><Languages size={16}/>{tr("语言")}</span>
        {!compact && <small>{tr("界面、推文翻译和二创推荐将使用所选语言。原帖与账号名保持原样。")}</small>}
      </span>
      <span className="locale-control">
        <select ref={picker} value={selected} aria-label={tr("语言")} disabled={busy} onChange={e=>void change(e.target.value)}>
          {Object.entries(languages).map(([id,label])=><option key={id} lang={id} value={id}>{label}</option>)}
        </select>
        <ChevronDown size={16} aria-hidden />
      </span>
    </label>
    {failed && <small className="form-error" role="alert">{tr("无法保存语言，已保留原设置。请重试。")}</small>}
  </div>
}

