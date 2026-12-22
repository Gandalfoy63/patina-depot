import { useEffect, useState } from "react";

const CONFIRM_MS = 2_500;

/**
 * Copies text and says for a moment that it did. Browsers refuse the clipboard
 * without https or permission: the caller then shows the text to copy by hand.
 */
export function useCopy() {
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  useEffect(() => {
    if (state !== "copied") return;
    const timer = window.setTimeout(() => setState("idle"), CONFIRM_MS);
    return () => window.clearTimeout(timer);
  }, [state]);
  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setState("copied");
    } catch {
      setState("failed");
    }
  };
  return { copy, state };
}
