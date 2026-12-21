import { locale, tr, traditional } from "../i18n/language.ts";

// Formatting only. Matching, inventory and leader requirements continue to use
// the original model. Never discard an unrecognised condition or a number.
export function groupText(group:string) {
  if (locale==="en") return tr(group).replace(/^(ID)?(\d+)期生$/, (_,branch,n)=> (branch?"ID ":"")+"Gen "+n);
  return tr(group);
}
export function skillText(raw:string) {
  if (!raw || locale==="zh-CN" || locale==="zh-TW") return traditional(raw);
  const ja = locale==="ja";
  function segment(text:string): string {
    const attribute = (x:string) => groupText(x.replace(/类型的?角色$/,""));
    return text
      .replace(/%([生G])/g,"%，$1")
      .replace(/，且|，/g," · ")
      .replace(/范围内面板效果/g,ja?"範囲内のボード効果 ":"Panels in range ")
      .replace(/队内至少(\d+)名([^时]+)时(?: · )?/g,(_,n,t)=>ja ? attribute(t)+n+"人以上で " : n+"+ "+attribute(t)+" in team → ")
      .replace(/领队为([^时]+)时/g,(_,g)=>ja ? attribute(g)+"がリーダーなら " : attribute(g)+" leader → ")
      .replace(/每(\d+)秒以(高|中等|低)概率(?:发动 · )?/g,(_,sec,p)=>{
        const chance = p==="高"?["high","高"]:p==="中等"?["medium","中"]:["low","低"];
        return ja ? sec+"秒ごとに"+chance[1]+"確率で " : "Every "+sec+"s, "+chance[0]+" chance · ";
      })
      .replace(/在(\d+)秒内/g,(_,n)=>ja?n+"秒間 ":"For "+n+"s · ")
      .replace(/达成(\d+)连击以上/g,(_,n)=>ja?n+"コンボ以上で ":n+"+ combo → ")
      .replace(/生命值在(\d+)点以上时(?: · )?/g,(_,n)=>ja?"ライフ"+n+"以上で ":"Life ≥ "+n+" → ")
      .replace(/令?(\d+)名([^的，。]+?)(类型的?角色|的)/g,(_,n,g)=>ja?attribute(g)+n+"人の ":n+" "+attribute(g)+" members · ")
      .replace(/全员/g,ja?"全員の":"Team · ")
      .replace(/自身的/g,ja?"自身の":"Self · ")
      .replace(/生命值恢复(\d+)点/g,(_,n)=>ja?"ライフ"+n+"回復":"Restore "+n+" life")
      .replace(/GOOD以上变为PERFECT/g,ja?"GOOD以上をPERFECTに変更":"GOOD or better → PERFECT")
      .replace(/得分辅助效果/g,ja?"スコアサポート ":"Score support ")
      .replace(/得分/g,ja?"スコア":"Score")
      .replace(/技能发动概率/g,ja?"スキル発動率":"Activation rate")
      .replace(/表演|感性|技巧|全属性/g,word=>tr(word))
      .trim();
  }
  const result=raw.split("。").map(segment).join(" / ");
  const values=(s:string)=>s.match(/\d+(?:\.\d+)?%?/g)?.sort().join(",") || "";
  return values(raw)===values(result) ? result : raw;
}

