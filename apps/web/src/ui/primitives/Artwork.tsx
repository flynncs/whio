import './artwork.css'

export type ArtworkSize = 24 | 32 | 40 | 44 | 48 | 56 | 64 | 120 | 200 | 220 | 'fill'

/** square covers at fixed sizes. artists are round. decorative by default (alt=""). */
export function Artwork({ src, size, alt = '', round, lift }: { src?: string; size: ArtworkSize; alt?: string; round?: boolean; lift?: boolean }) {
  const px = size === 'fill' ? undefined : size
  return <img className="w-art" src={src} alt={alt} width={px} height={px} data-size={size} data-round={round || undefined} data-lift={lift || undefined} loading="lazy" />
}

/** 2×2 cover grid for playlists. */
export function Mosaic({ srcs, size }: { srcs: string[]; size: number }) {
  return (
    <div className="w-mosaic" style={{ width: size, height: size }} aria-hidden="true">
      {srcs.slice(0, 4).map((s, i) => <img key={i} src={s} alt="" />)}
    </div>
  )
}
