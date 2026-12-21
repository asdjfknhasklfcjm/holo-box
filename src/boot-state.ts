// A non-sensitive signal for delayed WebView startup diagnostics.
// Keep this dependency-free so it runs before component initialization.
const state = window as Window & { __hbEntry?: boolean; __hbEntryError?: boolean };
state.__hbEntry=true;
function failed() {
  if (document.querySelector("#boot-stage")) state.__hbEntryError=true;
}
window.addEventListener("error",failed);
window.addEventListener("unhandledrejection",failed);
setTimeout(()=>{
  window.removeEventListener("error",failed);
  window.removeEventListener("unhandledrejection",failed);
},16000);
export {};
