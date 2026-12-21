import {errorText} from "./i18n/errors.ts";
import { useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Languages } from "lucide-react";
import { tr, languages, locale } from "./i18n/language";
import type { Activity, Translation } from "./types";

interface Result {
  key: string;
  translation?: Translation;
  visible?: boolean;
  translating?: boolean;
  error?: string;
}

export function useTweetTranslation(activity: Activity) {
  const original = activity.summary || activity.title;
  const target = locale;
  // The same row can receive an edit, a different language or a new activity
  // while a slow request is in flight. Never render a previous reply there.
  const key = JSON.stringify([target, activity.id, original]);
  const request = useRef(0);
  const [saved, set] = useState<Result>();
  const current = saved?.key === key ? saved : undefined;
  const showTranslation = !!current?.visible && !!current.translation;

  async function toggle() {
    if (current?.translation) { set({...current, visible: !showTranslation}); return; }
    const ticket = ++request.current;
    set({key, translating:true});
    try {
      const translation = await invoke<Translation>("translate_tweet", {id: activity.id, target});
      if (ticket === request.current) set({key, translation, visible:true});
    } catch (error) {
      if (ticket === request.current) set({key, error:errorText(error)});
    }
  }
  return { text: showTranslation && current?.translation ? current.translation.text : original, showTranslation,
    translating: !!current?.translating, error: current?.error ?? "", toggle, available: activity.platform === "x" && activity.kind === "post" };
}

export function TweetTranslationActions({ state }: { state: ReturnType<typeof useTweetTranslation> }) {
  if (!state.available) return null;
  return <div className="translation-actions">
    <button type="button" className="subtle" disabled={state.translating} aria-pressed={state.showTranslation} onClick={() => void state.toggle()}>
      <Languages size={14} /> {tr(state.translating ? "正在翻译…" : state.showTranslation ? "显示原文" : "显示翻译")}
    </button>
    {state.showTranslation && <span className="muted">{languages[locale]} · {tr("机器翻译")}</span>}
    {state.error && <span className="form-error" role="status">{state.error}</span>}
  </div>;
}
