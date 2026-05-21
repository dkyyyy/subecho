import { useState } from "react";
import { tauri, type WordEntry } from "@/lib/tauri";

export function useDictLookup() {
  const [entry, setEntry] = useState<WordEntry | null>(null);
  const [loading, setLoading] = useState(false);
  const [anchorWord, setAnchorWord] = useState<string | null>(null);

  async function lookup(word: string) {
    setAnchorWord(word);
    setLoading(true);
    try {
      const result = await tauri.lookupWord(word);
      setEntry(result);
    } finally {
      setLoading(false);
    }
  }

  function clear() {
    setEntry(null);
    setAnchorWord(null);
  }

  return { entry, loading, anchorWord, lookup, clear };
}
