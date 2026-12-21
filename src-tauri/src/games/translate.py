"""Offline helper. Only public card fields on stdin; never sends requests."""
import json
import os
import re
import sys
from pathlib import Path

os.environ.update(HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1", HF_HUB_DISABLE_TELEMETRY="1")
terms = {
    "SP Oshi Skill": "SP推技", "Oshi Skill": "推技", "Oshi Stage Skill": "推舞台技",
    "Collab Effect": "联动效果", "Bloom Effect": "绽放效果", "Keyword": "关键词",
    "Center holomem": "中心成员", "collab holomem": "联动成员",
    "back holomem": "后排成员", "back stage": "后排", "back position":"后排",
    "holomem": "成员", "holomens": "成员", "holomems": "成员", "holomen":"成员",
    "Cheer Deck": "应援牌库", "cheers":"应援牌", "cheer": "应援牌",
    "holo Power": "Holo Power", "Archive": "弃牌区", "deck": "牌库",
    "Arts": "技艺", "Baton Pass": "换位", "Support card":"支援卡", "Support cards":"支援卡",
    "Buzz": "Buzz", "stage":"舞台", "life":"生命", "gift":"天赋", "Debut":"Debut",
    "1st":"1st", "2nd":"2nd", "this turn":"本回合", "draw":"抽取", "hand":"手牌",
    "ホロメン":"成员","センターメンバー":"中心成员","アーツ":"技艺","ホロパワー":"Holo Power",
    "エール":"应援牌","デッキ":"牌库","このターン":"本回合","ブルームエフェクト":"绽放效果",
    "キーワード":"关键词","コラボエフェクト":"联动效果","アーカイブ":"弃牌区",
    "ターンに1回":"每回合1次","ゲームに1回":"每局1次","ターン":"回合","推しスキル":"推技",
    "推しステージスキル":"推舞台技","ステージ":"舞台","手札":"手牌","ギフト":"天赋",
    "ダウン":"击倒","バトンタッチ":"换位","エクストラ":"额外规则",
}
lookup = {k.lower():v for k,v in terms.items()}
pattern = re.compile("|".join((r"(?<![A-Za-z])"+re.escape(k)+r"(?![A-Za-z])" if k.isascii() else re.escape(k))
                              for k in sorted(terms,key=len,reverse=True)),re.I)
def normalize(source, result):
    rules={
        "自分のデッキをシャッフルする。":"将自己的牌库洗牌。",
        "then, shuffle your deck.":"然后将自己的牌库洗牌。",
        "エクストラ · このホロメンはデッキに何枚でも入れられる":"额外规则 · 牌库中可放入任意张此成员卡。",
        "extra · you may include any number of this holomem in the deck":"额外规则 · 牌库中可放入任意张此成员卡。",
        "エクストラ · このホロメンがダウンした時、自分のライフ-2":"额外规则 · 此成员被击倒时，自己的生命值 −2。",
        "extra · if this holomem is downed, you get life-2":"额外规则 · 此成员被击倒时，自己的生命值 −2。",
        "エクストラ · このホロメンはbloomできない":"额外规则 · 此成员不能绽放（Bloom）。",
        "extra · this holomem cannot bloom":"额外规则 · 此成员不能绽放（Bloom）。",
    }
    if source.startswith(("■ホロメンがステージから離れる時","■If a holomem leaves the stage")) and source.count("■")==2 and ("Baton Pass" in source or "バトンタッチ" in source):
        return "成员离开舞台时，将该成员的全部应援牌置于弃牌区。换位时，将该成员指定数量的应援牌置于弃牌区。"
    rules.update({"こんぺこー!":"Konpeko！","アロ~ナ!":"阿萝～娜！","さすしし":"不愧是狮白","サイコロを1回振れる:偶数の時、このアーツ+20。":"可以掷 1 次骰子。若为偶数，此技艺 +20。"})
    if source.lower() in rules:return rules[source.lower()]
    for old,new in {"混合自己的牌堆":"将自己的牌库洗牌","将牌库重新混合":"将牌库洗牌","牌堆":"牌库","牌组":"牌库","[1/回合]":"[每回合1次]","[1/游戏]":"[每局1次]","协作成员":"联动成员","奥希技能":"推技"}.items():
        result=result.replace(old,new)
    return result
def prepare(text):
    raw = re.sub(r"\[1/(?:Turn|Game)\]",lambda m:"[每回合1次]" if "turn" in m[0].lower() else "[每局1次]",text,flags=re.I)
    raw = raw.replace("センターホロメン","中心成员").replace("コラボホロメン","联动成员")
    raw = raw.replace("Buzz or 2nd","Buzz或2nd").replace("your opponent's","对方的").replace("your ","我方的")
    return pattern.sub(lambda m:lookup[m[0].lower()],raw)
def clean(text):
    for old,new in {"全息图":"成员","全息人物":"成员","全息体":"成员","全息生物":"成员","应援牌牌":"应援牌",
                    "攻击技艺":"技艺","艺术":"技艺","嗡嗡声":"Buzz","中央成员":"中心成员","协作成员":"联动成员",
                    "官方成员":"成员","奥希技能":"推技","卡组":"牌库","存档":"弃牌区"}.items():
        text=text.replace(old,new)
    return text.strip()
def batch(phrases):
    if not phrases:return {}
    import mlx_lm
    directory=Path.home()/".cache/huggingface/hub/models--mlx-community--Hy-MT2-1.8B-4bit/snapshots"
    path=Path(sys.executable).parent.parent/"model"
    if not (path/"model.safetensors").is_file():
        path=next(p for p in sorted(directory.iterdir(),reverse=True) if (p/"model.safetensors").is_file())
    model,tok=mlx_lm.load(str(path))
    def prompt(s):
        return [120000,120006]+tok.encode("将以下文本翻译为简体中文，保留数字和游戏术语，只输出翻译结果：\n"+prepare(s))+[120007]
    data=[(s,prompt(s)) for s in dict.fromkeys(phrases) if s.strip() and len(s)<2000]
    data.sort(key=lambda row:len(row[1]))
    results={}
    for i in range(0,len(data),20):
        part=data[i:i+20]
        r=mlx_lm.batch_generate(model,tok,[b for a,b in part],max_tokens=min(520,int(len(part[-1][1])*1.65)+25))
        for (s,_),ans in zip(part,r.texts):
            t=clean(ans.split("<｜")[0])
            if t: results[s]=normalize(s,t)
    return results
art=re.compile(r"^(?:Arts|アーツ) · ((?:[緑赤青紫黄白◇] )+)(.+?) (\d{1,3}[-+±×]?)(?: ([白黄紫緑赤青]\+\d+))?(?: (.*))?$")
def parts(source):
    m=art.match(source.replace("United AREA 15 ","United AREA_15 "))
    if not m:return None
    cost,name,value,bonus,effect=m.groups()
    return cost,name.replace("AREA_15","AREA 15"),value,bonus,effect
def assemble(fields,tr):
    cost,name,damage,bonus,effect=fields
    out="技艺 · "+cost+"｜"+tr.get(name,name)+"　伤害 "+damage
    if bonus: out+="　"+bonus
    if effect:out+="\n"+tr.get(effect,effect)
    return out
def translate(phrases):
    todo=[]
    for s in phrases:
        fields=parts(s)
        if fields:todo.extend([x for x in (fields[1],fields[4]) if x])
        else:todo.append(s)
    raw=batch(todo)
    return {s:assemble(parts(s),raw) if parts(s) else raw[s] for s in phrases if parts(s) or s in raw}
if __name__=="__main__":
    strings=json.load(sys.stdin)
    if not isinstance(strings,list) or len(strings)>5000:raise ValueError("unexpected batch")
    print(json.dumps(translate(strings),ensure_ascii=False))

