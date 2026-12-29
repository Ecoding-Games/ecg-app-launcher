/** Tono (OKLCH, en grados) que tiñe la ventana según el juego elegido. */

/** Tono estable para juegos sin portada o mientras se lee. */
export function hueFromId(id: string): number {
  let hash = 0;
  for (const c of id) hash = (hash * 31 + c.charCodeAt(0)) >>> 0;
  return hash % 360;
}

/** Tono dominante de la portada; los colores vivos pesan más que los grises. */
export async function hueFromCover(url: string): Promise<number | null> {
  const size = 32;
  const image = new Image();
  image.src = url;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) return null;
  context.drawImage(image, 0, 0, size, size);
  const { data } = context.getImageData(0, 0, size, size);

  const buckets = Array.from({ length: 24 }, () => ({ a: 0, b: 0, weight: 0 }));
  for (let i = 0; i < data.length; i += 4) {
    const [a, b] = oklab(data[i], data[i + 1], data[i + 2]);
    const chroma = Math.hypot(a, b);
    if (chroma < 0.03) continue;
    const bucket = buckets[Math.floor((degrees(a, b) / 360) * buckets.length) % buckets.length];
    bucket.a += a;
    bucket.b += b;
    bucket.weight += chroma;
  }
  const top = buckets.reduce((best, next) => (next.weight > best.weight ? next : best));
  return top.weight > 0 ? degrees(top.a, top.b) : null;
}

const degrees = (a: number, b: number) => ((Math.atan2(b, a) * 180) / Math.PI + 360) % 360;

function oklab(red: number, green: number, blue: number): [number, number] {
  const linear = (v: number) =>
    v <= 10.3 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4;
  const [r, g, b] = [linear(red), linear(green), linear(blue)];
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  return [
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}
