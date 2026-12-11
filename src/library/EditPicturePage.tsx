import {
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react";

import type { ShelfPhotoFinish, ShelfPictureStyle } from "../platform";
import { PhotoFrameArt } from "./shelfObjectArt";
import { PICTURE_PRESETS, downscaleImageFile } from "./shelfPicture";

/**
 * The Edit picture page: a full takeover for one framed photo, opened by
 * tapping the frame's Edit picture control (or *Make it yours* in Decorate).
 *
 * Nothing is written while it is open. The page edits a local copy; Done hands
 * the copy back (the wall then writes it, for a new piece through the normal
 * placement, for a standing photo through `updateShelfObjectPicture`), and
 * Cancel or Escape throws the copy away. Dragging the preview repositions the
 * picture exactly as the shelf will paint it, because both read the same
 * `panX/panY` background-position percent.
 */

export interface EditPicturePageProps {
  /** The dressing to start from (a standing photo's, or the defaults). */
  initial: ShelfPictureStyle;
  /** The page's title, e.g. "Your picture" for a new framing. */
  title?: string;
  onDone: (style: ShelfPictureStyle) => void;
  onCancel: () => void;
}

const FINISHES: ReadonlyArray<{ id: ShelfPhotoFinish; label: string }> = [
  { id: "black", label: "Black" },
  { id: "gilt", label: "Gilt" },
  { id: "walnut", label: "Walnut" },
  { id: "silver", label: "Silver" },
];

export function EditPicturePage({
  initial,
  title = "Edit picture",
  onDone,
  onCancel,
}: EditPicturePageProps) {
  const [style, setStyle] = useState<ShelfPictureStyle>(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);
  const dragRef = useRef<{
    x: number;
    y: number;
    panX: number;
    panY: number;
  } | null>(null);

  useEffect(() => {
    const escape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      onCancel();
    };
    document.addEventListener("keydown", escape);
    document.body.classList.add("decorate-open");
    return () => {
      document.removeEventListener("keydown", escape);
      document.body.classList.remove("decorate-open");
    };
  }, [onCancel]);

  const patch = (next: Partial<ShelfPictureStyle>) =>
    setStyle((current) => ({ ...current, ...next }));

  const chooseFile = async (file: File | undefined) => {
    if (!file) return;
    setBusy(true);
    setError(null);
    try {
      const imageDataUrl = await downscaleImageFile(file);
      patch({ imageDataUrl, panX: 50, panY: 50 });
    } catch {
      setError("That picture could not be read. Try a JPG, PNG or HEIC photo.");
    } finally {
      setBusy(false);
    }
  };

  const onPanDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    dragRef.current = {
      x: event.clientX,
      y: event.clientY,
      panX: style.panX,
      panY: style.panY,
    };
    try {
      event.currentTarget.setPointerCapture?.(event.pointerId);
    } catch {
      // Capture is an enhancement; the page still gets the moves.
    }
  };
  const onPanMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current;
    if (!drag) return;
    const rect = event.currentTarget.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;
    // Whole percent: the core stores pan as INTEGER columns and the Tauri
    // wire refuses a fractional i64 outright (a bare string rejection the
    // placement notice could only report generically), so the drag never
    // puts a fraction into the style.
    const clamp = (v: number) => Math.round(Math.max(0, Math.min(100, v)));
    setStyle((current) => ({
      ...current,
      panX: clamp(drag.panX - ((event.clientX - drag.x) / rect.width) * 70),
      panY: clamp(drag.panY - ((event.clientY - drag.y) / rect.height) * 70),
    }));
  };
  const endPan = () => {
    dragRef.current = null;
  };

  return (
    <div
      className="edit-picture-page"
      data-testid="edit-picture-page"
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      <div className="edit-picture-head">
        <button
          type="button"
          className="decorate-done"
          data-testid="edit-picture-cancel"
          onClick={onCancel}
        >
          Cancel
        </button>
        <h2>{title}</h2>
        <button
          type="button"
          className="decorate-done edit-picture-done"
          data-testid="edit-picture-done"
          disabled={busy}
          onClick={() => onDone(style)}
        >
          Done
        </button>
      </div>

      <div className="edit-picture-scroll">
        <div className="edit-picture-stage">
          <div
            className="edit-picture-preview"
            data-testid="edit-picture-preview"
            onPointerDown={onPanDown}
            onPointerMove={onPanMove}
            onPointerUp={endPan}
            onPointerCancel={endPan}
            aria-label="Drag to reposition the picture"
          >
            <PhotoFrameArt picture={style} />
          </div>
          <div className="edit-picture-board" aria-hidden="true" />
        </div>

        <div className="edit-picture-controls">
          <h3>Picture</h3>
          <div className="edit-picture-row">
            <button
              type="button"
              className="edit-picture-btn"
              data-testid="edit-picture-choose"
              disabled={busy}
              onClick={() => fileRef.current?.click()}
            >
              {busy ? "Reading…" : "Choose your own photo…"}
            </button>
            <input
              ref={fileRef}
              type="file"
              accept="image/*"
              hidden
              aria-label="Choose your own photo"
              onChange={(event) => {
                void chooseFile(event.target.files?.[0]);
                event.target.value = "";
              }}
            />
          </div>
          {error ? (
            <p className="edit-picture-error" role="alert">
              {error}
            </p>
          ) : null}
          <div className="edit-picture-row" role="group" aria-label="Preset pictures">
            {PICTURE_PRESETS.map((preset) => (
              <button
                key={preset.id}
                type="button"
                className="edit-picture-chip"
                data-testid={`edit-picture-preset-${preset.id}`}
                aria-pressed={style.imageDataUrl === preset.dataUrl}
                onClick={() => {
                  setError(null);
                  patch({ imageDataUrl: preset.dataUrl, panX: 50, panY: 50 });
                }}
              >
                {preset.label}
              </button>
            ))}
          </div>

          <h3>Frame finish</h3>
          <div className="edit-picture-row" role="group" aria-label="Frame finish">
            {FINISHES.map((finish) => (
              <button
                key={finish.id}
                type="button"
                className={`edit-picture-swatch sw-${finish.id}`}
                data-testid={`edit-picture-finish-${finish.id}`}
                aria-label={`${finish.label} frame`}
                aria-pressed={style.finish === finish.id}
                onClick={() => patch({ finish: finish.id })}
              />
            ))}
          </div>

          <label className="edit-picture-label" htmlFor="edit-picture-crop">
            Crop <span className="muted">({style.cropZoom}%)</span>
          </label>
          <input
            id="edit-picture-crop"
            data-testid="edit-picture-crop"
            type="range"
            min={100}
            max={220}
            value={style.cropZoom}
            onChange={(event) => patch({ cropZoom: Number(event.target.value) })}
          />

          <div className="edit-picture-row" style={{ marginTop: 12 }}>
            <button
              type="button"
              className="edit-picture-btn"
              data-testid="edit-picture-mat"
              aria-pressed={style.mat}
              onClick={() => patch({ mat: !style.mat })}
            >
              {style.mat ? "Mat on" : "Mat off"}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
