// A contact's or an account's picture from a file, the clipboard or a drop: raster formats only
// (SVG refused), centre-cropped to a square, at most 256 px, flattened onto white and re-encoded as
// JPEG under a size cap. The backend decodes and re-encodes it once more before storing it.

export const PICTURE_TYPES = ['image/png', 'image/jpeg', 'image/webp', 'image/gif', 'image/bmp'];
export const PICTURE_ACCEPT = PICTURE_TYPES.join(',');
const MAX_PX = 256;
const MAX_DATA_URL = 64 * 1024;

/** The picture as a JPEG data URL, or null when the file is not a raster image that decodes. */
export async function pictureFromBlob(blob: Blob): Promise<string | null> {
  if (!PICTURE_TYPES.includes(blob.type)) return null;
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(blob); // a GIF gives its first frame
  } catch {
    return null;
  }
  const side = Math.min(bitmap.width, bitmap.height);
  const size = Math.min(side, MAX_PX);
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext('2d');
  if (!ctx || side === 0) { bitmap.close(); return null; }
  ctx.fillStyle = '#fff';
  ctx.fillRect(0, 0, size, size);
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, size, size);
  bitmap.close();
  for (const quality of [0.9, 0.8, 0.7, 0.6, 0.5]) {
    const url = canvas.toDataURL('image/jpeg', quality);
    if (url.length <= MAX_DATA_URL) return url;
  }
  return null;
}

/** The first picture file in a paste or a drop, or null. */
export function pictureFile(data: DataTransfer | null | undefined): File | null {
  return Array.from(data?.files ?? []).find((f) => PICTURE_TYPES.includes(f.type)) ?? null;
}
