import {useEffect, useRef, useState} from "react";
import {invoke} from "@tauri-apps/api/core";

// The user may revoke access in System Settings while this window is open.
// Check again on focus and ignore reads that raced the authorization dialog.
export function useBannerAccess(active: boolean) {
  const [access, setAccess] = useState<number | null>(null);
  const [requesting, setRequesting] = useState(false);
  const revision = useRef(0);
  useEffect(() => {
    if (!active) { setAccess(null); return; }
    if (requesting) return;
    const check = async () => {
      const read = ++revision.current;
      try {
        const result = await invoke<number>("notification_access", {request:false});
        if (read === revision.current) setAccess(result);
      } catch {
        if (read === revision.current) setAccess(-1);
      }
    };
    void check();
    window.addEventListener("focus", check);
    return () => { ++revision.current; window.removeEventListener("focus", check); };
  }, [active, requesting]);
  const request = async () => {
    ++revision.current;
    setRequesting(true);
    try {
      const result = await invoke<number>("notification_access", {request:true});
      setAccess(result);
      return result === 2;
    } finally {
      setRequesting(false);
    }
  };
  return {access,request,requesting};
}
