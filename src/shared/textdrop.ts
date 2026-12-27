// Words dragged over the page (from the app itself or another one; in the app's windows Rust textdrop.rs lets them through,
// files go to attachments/target.ts): only a box to write in takes them. Anywhere else nothing falls: no copy cursor, and a
// link let go there never opens in the window.
const words = (e: DragEvent) => {
  const t = e.target instanceof Element ? e.target : (e.target as Node | null)?.parentElement;
  return !e.dataTransfer?.types.includes("Files") && !!t?.closest(":read-write");
};

export function startTextDrop() {
  const nowhere = (e: DragEvent) => {
    if (e.defaultPrevented || words(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "none";
  };
  window.addEventListener("dragover", nowhere);
  window.addEventListener("drop", nowhere);
}
