/**
 * Tanda merek: berkas logo yang sama dengan aplikasi lama (`logo_dmi.png`),
 * dipakai di halaman masuk, kepala percakapan, dan jawaban asisten.
 */
export function BrandMark({ className = "h-6 w-6" }: { className?: string }) {
  return (
    <img
      src="/logo_dmi.png"
      alt="darkotech AI"
      className={`${className} object-contain`}
      draggable={false}
    />
  );
}
