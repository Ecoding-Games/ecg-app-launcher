/** Dibujos que acepta el servicio de cuentas: trazo en un lienzo de 24 × 24 y tono del fondo. */
export const avatars: Record<string, { label: string; path: string; hue: number }> = {
  estrella: { label: "Estrella", hue: 85, path: "M12 3l2.7 5.8 6.3.8-4.6 4.4 1.2 6.3L12 17.200l-5.6 3.1 1.2-6.300L3 9.600l6.3-.8z" },
  rayo: { label: "Rayo", hue: 300, path: "M13.5 2.500L5 13.500h5.500L9.5 21.5 19 10h-6z" },
  corona: { label: "Corona", hue: 25, path: "M3 7.500l4.5 4L12 5l4.5 6.5 4.5-4L19 19H5z" },
  luna: { label: "Luna", hue: 260, path: "M15 3a9 9 0 1 0 6 13A8 8 0 0 1 15 3z" },
  llama: { label: "Llama", hue: 45, path: "M12.5 2c.5 4-5.5 6.5-5.5 12a5.5 5.5 0 0 0 11 1c.3-3-1.5-4.5-2-6.5-1 .8-1.5 1.5-1.6 2.800C13 9 14.5 5 12.5 2z" },
  gota: { label: "Gota", hue: 225, path: "M12 2.500c3 4 6.5 7.5 6.5 12a6.5 6.5 0 0 1-13 0c0-4.5 3.5-8 6.5-12z" },
  hoja: { label: "Hoja", hue: 145, path: "M20.5 3.500c1 9-2 15.5-9 15.5-2 0-3.5-.6-4.7-1.700L4.5 20 3 18.500l2.5-2.700C2.5 9 9 4 20.5 3.500z" },
  diamante: { label: "Diamante", hue: 190, path: "M7 4h10l4.5 6L12 21 2.5 10z" },
};
