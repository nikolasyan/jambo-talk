/**
 * Reduz a foto de perfil pra um quadrado pequeno em JPEG, como data URL.
 *
 * A foto viaja pela rede junto com o nome, então precisa ser pequena:
 * 128×128 em JPEG fica em torno de 5 a 10 KB, bem abaixo do limite de 48 KB.
 */
export async function avatarFromFile(file: File, size = 128): Promise<string> {
  const bitmap = await createImageBitmap(file);
  const side = Math.min(bitmap.width, bitmap.height);
  const sx = (bitmap.width - side) / 2;
  const sy = (bitmap.height - side) / 2;

  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Não consegui preparar a foto.");
  ctx.drawImage(bitmap, sx, sy, side, side, 0, 0, size, size);
  bitmap.close();

  return canvas.toDataURL("image/jpeg", 0.82);
}
