// C09P in design/art-motion. Sample the prototype curves for Web Animations
// so the compositor can keep moving while the original image decodes.
export type Transform = {scale:number; x:number; y:number};
export const fit: Transform = {scale:1, x:0, y:0};
const smooth = (t:number) => t*t*(3-2*t);
const clamp = (t:number) => Math.min(1, Math.max(0,t));
const out = (t:number) => 1-(1-t)**3;
const pose = (x:number,y:number,s:number) =>
  `translate3d(${x}px,${y}px,0) scale(${s})`;

export function fittedSize(width:number,height:number,stage:{width:number;height:number}) {
  if (!width || !height) return stage;
  const factor = Math.min(stage.width/width, stage.height/height);
  return {width:width*factor,height:height*factor};
}

export function foldFrame(t:number,closing:boolean,view:Transform,
  target:{dx:number;dy:number;ratio:number;height:number}) {
  const p = closing ? 1-t : t;
  const v = closing ? smooth(p) : out(p);
  const progress = closing ? smooth(clamp((p-.24)/.76)) : v;
  const scale = target.ratio*(1-progress) + progress + (view.scale-1)*v;
  const arc = closing || t===1 ? 0 : Math.sin(v*Math.PI)*Math.min(85,target.height*.2);
  return {
    transform:pose(target.dx*(1-out(p))+view.x*v, target.dy*(1-out(p))+view.y*v-arc, scale),
    crop:(1-v)/scale,
  };
}

export function slideFrame(t:number,dir:number,stageWidth:number,old:boolean,view:Transform) {
  const v = smooth(t), remaining = 1-v;
  const distance = dir*stageWidth;
  if (!old) return {transform:pose(distance*remaining,0,1),opacity:1};
  const scale = (1+(view.scale-1)*remaining)*(1-.14*v);
  return {
    transform:pose(view.x*remaining-distance*.21*v,view.y*remaining,scale),
    opacity:remaining,
  };
}

export function artMotionEnabled() {
  return document.documentElement.dataset.motion!=="less" &&
    !matchMedia("(prefers-reduced-motion: reduce)").matches && typeof Element.prototype.animate==="function";
}

export function artTile(index:number,id:string) {
  return document.querySelector<HTMLButtonElement>(
    `.art-card[data-art-index="${index}"][data-art-id="${CSS.escape(id)}"] .art-open`);
}

type Motion = {cancel:()=>void};
function animate(dialog:HTMLDialogElement,ms:number,done:()=>void,
  setup:(add:(el:Element,frame:(t:number)=>Keyframe)=>void)=>void):Motion {
  const animations: Animation[] = [];
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let stopped = false;
  function cancel(){
    if(stopped)return;
    stopped=true;
    window.removeEventListener("resize",finish);
    reduced.removeEventListener("change",finish);
    animations.forEach(a=>a.cancel());
    dialog.classList.remove("art-moving");
  }
  function finish(){if(!stopped){cancel();done()}}
  dialog.classList.add("art-moving");
  setup((el,frame)=>{
    const frames=Array.from({length:31},(_,i)=>frame(i/30));
    animations.push(el.animate(frames,{duration:ms,fill:"both"}));
  });
  window.addEventListener("resize",finish);
  reduced.addEventListener("change",finish);
  void Promise.allSettled(animations.map(a=>a.finished)).then(finish);
  return {cancel};
}

function imageSize(layer:HTMLElement,box:DOMRect,thumb?:HTMLImageElement|null) {
  const img=layer.querySelector("img");
  const source=img?.naturalWidth ? img : thumb;
  return fittedSize(source?.naturalWidth??0,source?.naturalHeight??0,box);
}

export function fold(dialog:HTMLDialogElement,tile:HTMLButtonElement|null,closing:boolean,
  view:Transform,page:number,done:()=>void):Motion {
  const stage=dialog.querySelector<HTMLElement>(".art-stage")!;
  const layer=stage.querySelector<HTMLElement>(".art-current")!;
  const box=stage.getBoundingClientRect();
  const thumb=tile?.querySelector("img");
  const size=imageSize(layer,box,thumb);
  const card=tile?.getBoundingClientRect();
  if(!card?.width || !card.height || !box.width || !box.height){
    return animate(dialog,150,done,add=>add(dialog,t=>({opacity:closing?1-t:t})));
  }
  // The grid crops very tall and wide thumbnails; the viewer always fits the original.
  const ratio=Math.max(card.width/size.width,card.height/size.height);
  const dx=card.left+card.width/2-box.left-box.width/2;
  const dy=card.top+card.height/2-box.top-box.height/2;
  const target={dx,dy,ratio,height:size.height};
  const x=(box.width*ratio-card.width)/2,y=(box.height*ratio-card.height)/2;
  return animate(dialog,closing?360:420,done,add=>{
    add(dialog.querySelector(".art-shade")!,t=>({opacity:smooth(clamp((closing?1-t:t)/.68))}));
    for(const el of dialog.querySelectorAll("header,footer,.art-zoom-controls")){
      add(el,t=>({opacity:smooth(clamp(((closing?1-t:t)-.58)/.42))}));
    }
    // Secondary pages return to the cover without changing which page is shown mid-flight.
    if(thumb && !page)add(thumb,()=>({opacity:0}));
    add(layer,t=>{
      const {transform,crop}=foldFrame(t,closing,view,target);
      return {
        transform,
        clipPath:`inset(${Math.max(0,y*crop)}px ${Math.max(0,x*crop)}px round ${12*crop}px ${12*crop}px 0 0)`,
        opacity:closing && (page || !thumb) ? clamp((1-t)*4) : 1,
      };
    });
  });
}

export function slide(dialog:HTMLDialogElement,dir:number,view:Transform,done:()=>void):Motion {
  const box=dialog.querySelector(".art-stage")!.getBoundingClientRect();
  return animate(dialog,380,done,add=>{
    for(const layer of dialog.querySelectorAll<HTMLElement>(".art-zoomed")){
      const old=layer.classList.contains("art-previous");
      add(layer,t=>slideFrame(t,dir,box.width,old,view));
    }
  });
}
