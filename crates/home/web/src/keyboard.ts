// A phone's keyboard covers the page and leaves its size as it was, and a page in a frame can't tell. So the whole of
// Grove takes the part that is left, and what a page keeps at its foot stays above the keys.

/** Less than any keyboard, and more than the bars a browser hides and shows. */
const KEYBOARD = 120;

export function keepClearOfKeyboard() {
  const seen = window.visualViewport;
  if (!seen) return;
  const root = document.documentElement;
  const fit = () => {
    // Zoomed in, less is seen too.
    const isOpen = seen.scale < 1.01 && window.innerHeight - seen.height > KEYBOARD;
    root.classList.toggle("has-keyboard", isOpen);
    root.style.setProperty("--seen-top", isOpen ? `${seen.offsetTop}px` : "0px");
    root.style.setProperty("--seen-height", isOpen ? `${seen.height}px` : "100%");
  };
  seen.addEventListener("resize", fit);
  seen.addEventListener("scroll", fit);
}
