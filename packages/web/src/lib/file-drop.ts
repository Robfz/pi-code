/** Whether a drag carries files (from the OS or the browser), not text, links or elements. */
export function isFileDrag(event: { dataTransfer: DataTransfer | null }): boolean {
  return event.dataTransfer?.types.includes("Files") === true;
}

/**
 * Keeps a file dropped outside a drop zone from opening in the tab, with the not-allowed cursor
 * while it's dragged there. A zone accepts a drag by calling `preventDefault` on `dragover`,
 * before the event reaches `target`. Returns the uninstaller.
 */
export function preventStrayFileDrops(target: Window = window): () => void {
  const onDragOver = (event: DragEvent) => {
    if (!isFileDrag(event) || event.defaultPrevented) return;
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "none";
  };
  const onDrop = (event: DragEvent) => {
    if (isFileDrag(event)) event.preventDefault();
  };
  target.addEventListener("dragover", onDragOver);
  target.addEventListener("drop", onDrop);
  return () => {
    target.removeEventListener("dragover", onDragOver);
    target.removeEventListener("drop", onDrop);
  };
}
