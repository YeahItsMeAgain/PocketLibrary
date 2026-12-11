import { platform, type ShelfObject, type ShelfPictureStyle } from "../platform";

/**
 * A framed photo's dressing: the defaults a fresh `photo` object carries, the
 * preset pictures the Edit picture page offers before the reader brings their
 * own, and the downscale that keeps a chosen file bounded. The picture itself
 * travels as a data URL (see `ShelfObject.imageDataUrl`): the core stores one
 * bounded string per photo, so no file-system or asset-protocol plumbing is
 * needed anywhere along the seam.
 */

const presetSVG = (inner: string): string =>
  "data:image/svg+xml;charset=utf-8," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 440 580">' +
      inner +
      "</svg>",
  );

export const PICTURE_PRESETS: ReadonlyArray<{
  id: string;
  label: string;
  dataUrl: string;
}> = [
  {
    id: "hills",
    label: "Hills at dusk",
    dataUrl: presetSVG(
      '<rect width="440" height="580" fill="#d9a05b"/>' +
        '<rect y="0" width="440" height="300" fill="#c97e4a"/>' +
        '<circle cx="330" cy="150" r="58" fill="#f2d492"/>' +
        '<path d="M0 330 L150 210 L300 330 L440 240 V580 H0Z" fill="#7a4a52"/>' +
        '<path d="M0 430 L180 330 L330 440 L440 370 V580 H0Z" fill="#453046"/>' +
        '<path d="M0 510 L220 430 L440 520 V580 H0Z" fill="#2b2030"/>' +
        '<rect x="58" y="96" width="54" height="10" rx="5" fill="#f6e3b4" opacity=".8"/>' +
        '<rect x="92" y="76" width="70" height="10" rx="5" fill="#f6e3b4" opacity=".6"/>',
    ),
  },
  {
    id: "portrait",
    label: "Studio portrait",
    dataUrl: presetSVG(
      '<rect width="440" height="580" fill="#33514f"/>' +
        '<circle cx="220" cy="250" r="150" fill="#b98a5e"/>' +
        '<path d="M220 96c84 0 140 62 140 148 0 30-6 54-16 74 30 10 52 30 66 62 14 32 20 74 20 124v76H10v-76c0-50 6-92 20-124 14-32 36-52 66-62-10-20-16-44-16-74C80 158 136 96 220 96Z" fill="#241826"/>' +
        '<circle cx="220" cy="236" r="96" fill="#3a2c3e"/>' +
        '<path d="M156 210c10-26 34-42 64-42s54 16 64 42c-18-12-40-18-64-18s-46 6-64 18Z" fill="#171118"/>' +
        '<ellipse cx="186" cy="250" rx="13" ry="8" fill="#171118"/>' +
        '<ellipse cx="254" cy="250" rx="13" ry="8" fill="#171118"/>' +
        '<path d="M196 304c14 10 34 10 48 0" stroke="#171118" stroke-width="7" fill="none" stroke-linecap="round"/>',
    ),
  },
  {
    id: "bauhaus",
    label: "Abstract",
    dataUrl: presetSVG(
      '<rect width="440" height="580" fill="#e8dcc2"/>' +
        '<circle cx="150" cy="180" r="110" fill="#c9542e"/>' +
        '<path d="M440 90v220H220Z" fill="#2e4a6b"/>' +
        '<rect x="40" y="380" width="360" height="46" fill="#171118"/>' +
        '<rect x="40" y="446" width="220" height="46" fill="#c9a86a"/>' +
        '<path d="M260 446h180v134H260Z" fill="#33514f"/>' +
        '<circle cx="350" cy="120" r="34" fill="#e8dcc2"/>',
    ),
  },
];

/** What a `photo` object carries until the reader edits it. */
export const DEFAULT_PICTURE_STYLE: ShelfPictureStyle = {
  finish: "black",
  mat: true,
  cropZoom: 100,
  panX: 50,
  panY: 50,
  imageDataUrl: PICTURE_PRESETS[0].dataUrl,
};

/** The dressing a stored object already carries, with defaults for old rows. */
export function pictureStyleOf(
  object: Partial<ShelfObject> | null | undefined,
): ShelfPictureStyle {
  return {
    finish: object?.finish ?? DEFAULT_PICTURE_STYLE.finish,
    mat: object?.mat ?? DEFAULT_PICTURE_STYLE.mat,
    cropZoom: object?.cropZoom ?? DEFAULT_PICTURE_STYLE.cropZoom,
    panX: object?.panX ?? DEFAULT_PICTURE_STYLE.panX,
    panY: object?.panY ?? DEFAULT_PICTURE_STYLE.panY,
    imageDataUrl: object?.imageDataUrl ?? DEFAULT_PICTURE_STYLE.imageDataUrl,
  };
}

/** Draw one decoded source onto a bounded canvas and read it back as JPEG. */
function drawToJpegDataUrl(
  source: CanvasImageSource,
  sourceWidth: number,
  sourceHeight: number,
  maxEdge: number,
): string {
  if (sourceWidth <= 0 || sourceHeight <= 0) {
    throw new Error("That picture could not be read.");
  }
  const scale = Math.min(1, maxEdge / Math.max(sourceWidth, sourceHeight));
  const width = Math.max(1, Math.round(sourceWidth * scale));
  const height = Math.max(1, Math.round(sourceHeight * scale));
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("That picture could not be read.");
  const paint = () =>
    context.drawImage(source, 0, 0, canvas.width, canvas.height);
  paint();
  // The core refuses a picture string over 600k chars, and a detailed
  // 640px JPEG can cross that at full quality — trade quality, then
  // size, until the stored string is safely under the bound instead of
  // letting the placement fail for a reason no depth lane can fix.
  let url = canvas.toDataURL("image/jpeg", 0.82);
  for (const quality of [0.68, 0.54, 0.42]) {
    if (url.length <= 550_000) break;
    url = canvas.toDataURL("image/jpeg", quality);
  }
  while (url.length > 550_000 && canvas.width > 160) {
    canvas.width = Math.max(80, Math.floor(canvas.width / 2));
    canvas.height = Math.max(80, Math.floor(canvas.height / 2));
    paint();
    url = canvas.toDataURL("image/jpeg", 0.5);
  }
  return url;
}

/** Decode through an `<img>` over a blob URL — the path desktop browsers take. */
async function decodeViaImgElement(file: File, maxEdge: number): Promise<string> {
  const url = URL.createObjectURL(file);
  try {
    const image = await new Promise<HTMLImageElement>((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new Error("That picture could not be read."));
      img.src = url;
    });
    return drawToJpegDataUrl(image, image.naturalWidth, image.naturalHeight, maxEdge);
  } finally {
    URL.revokeObjectURL(url);
  }
}

/**
 * Decode through `createImageBitmap`. On Android WebViews this reaches the
 * platform image decoder, which accepts formats the `<img>` path refuses
 * (HEIC/HEIF on devices whose WebView build has no HEIF `<img>` support), and
 * it applies EXIF orientation explicitly instead of relying on the element.
 */
async function decodeViaImageBitmap(file: File, maxEdge: number): Promise<string> {
  if (typeof createImageBitmap !== "function") {
    throw new Error("That picture could not be read.");
  }
  const bitmap = await createImageBitmap(file, {
    imageOrientation: "from-image",
  } as ImageBitmapOptions);
  try {
    return drawToJpegDataUrl(bitmap, bitmap.width, bitmap.height, maxEdge);
  } finally {
    bitmap.close();
  }
}

/**
 * Shrink a chosen image file to a bounded JPEG data URL: longest edge at most
 * `maxEdge` px, so the stored string stays far under the core's 600k bound.
 *
 * Decoding tries the WebView's own paths first, then hands the raw bytes to
 * the shell (`platform.decodePictureImage`): Android's platform decoders
 * accept every format the gallery holds — HEIC/HEIF and AVIF included —
 * where a WebView `<img>` rejects them outright. The shell answers with the
 * same bounded JPEG data URL, so whichever path succeeded the stored string
 * is shaped alike.
 */
export async function downscaleImageFile(
  file: File,
  maxEdge = 640,
): Promise<string> {
  const attempts: Array<() => Promise<string>> = [
    () => decodeViaImgElement(file, maxEdge),
    () => decodeViaImageBitmap(file, maxEdge),
  ];
  for (const attempt of attempts) {
    try {
      return await attempt();
    } catch {
      // Fall through to the next decoder; the last resort is the shell.
    }
  }
  // The shell path copies the file several times over the bridge (bytes →
  // base64 → JSON → native arrays), so it is kept for photo-sized files
  // only; anything larger refuses here instead of spending the memory.
  const MAX_NATIVE_DECODE_BYTES = 25 * 1024 * 1024;
  if (file.size <= MAX_NATIVE_DECODE_BYTES) {
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const decoded = await platform.decodePictureImage(bytes, maxEdge);
      if (decoded) return decoded;
    } catch {
      // Fall through to the refusal below.
    }
  }
  throw new Error("That picture could not be read.");
}
