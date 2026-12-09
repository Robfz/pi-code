import { type DragEvent, useRef, useState } from "react";
import { isFileDrag } from "@/lib/file-drop";

/**
 * A drop zone for files: spread `handlers` on its element. `over` is whether files are being
 * dragged over it while `enabled`; a drop then calls `onDrop`. While not `enabled` it refuses
 * file drops; other drags pass through.
 */
export function useFileDrop(enabled: boolean, onDrop: (files: File[]) => void) {
  // Entering a child fires `dragenter` on it before `dragleave` on the one left: the zone is
  // left when every enter has been matched.
  const depth = useRef(0);
  const [dragging, setDragging] = useState(false);

  const handlers = {
    onDragEnter(event: DragEvent) {
      if (!isFileDrag(event)) return;
      depth.current++;
      setDragging(true);
    },
    onDragLeave(event: DragEvent) {
      if (!isFileDrag(event)) return;
      depth.current = Math.max(0, depth.current - 1);
      if (depth.current === 0) setDragging(false);
    },
    onDragOver(event: DragEvent) {
      if (!isFileDrag(event)) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = enabled ? "copy" : "none";
    },
    onDrop(event: DragEvent) {
      if (!isFileDrag(event)) return;
      event.preventDefault();
      depth.current = 0;
      setDragging(false);
      if (enabled) onDrop([...event.dataTransfer.files]);
    },
  };

  return { over: enabled && dragging, handlers };
}
