import { useEffect, useState } from "react";

/** `value` once it has stopped changing for `delay` ms, so typing or dragging asks the server once, not per step. */
export function useSettled<T>(value: T, delay: number): T {
  const key = JSON.stringify(value);
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(JSON.parse(key) as T), delay);
    return () => clearTimeout(timer);
  }, [key, delay]);
  return settled;
}
