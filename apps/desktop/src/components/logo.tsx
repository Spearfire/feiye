/** The logo is drawn once for every size it is shown at, so that its straight edges fall on whole pixels. */
const DRAWINGS = {
  24: "M106.67 243.08A179.08 179.08 0 0 1 285.75 64H405.33A170.67 106.67 0 0 1 234.67 170.67A149.33 149.33 0 0 0 106.67 243.08ZM106.67 448V320A128 128 0 0 1 234.67 192H341.33A149.33 85.333 0 0 1 192 277.33V384Z",
  64: "M120 248.4A168.4 168.4 0 0 1 288.4 80H392A152 104 0 0 1 240 184A144 144 0 0 0 120 248.4ZM120 432V328A120 120 0 0 1 240 208H328A136 80 0 0 1 192 288V376Z",
  80: "M121.6 243.45A166.65 166.65 0 0 1 288.25 76.8H390.4A147.2 102.4 0 0 1 243.2 179.2A147.2 147.2 0 0 0 121.6 243.45ZM121.6 435.2V326.4A121.6 121.6 0 0 1 243.2 204.8H326.4A134.4 83.2 0 0 1 192 288V377.6Z",
}

/** The logo: an F made of two halves of a quill, in the middle of a dark tile. The hairline keeps the tile visible on dark. */
export function Logo({ size, className }: { size: keyof typeof DRAWINGS; className?: string }) {
  const pixel = 512 / size
  return (
    <svg viewBox="0 0 512 512" width={size} height={size} role="img" aria-label="Feiye" className={className}>
      <rect x={pixel / 2} y={pixel / 2} width={512 - pixel} height={512 - pixel} rx={112 - pixel / 2} strokeWidth={pixel} className="fill-[#0a0a0a] stroke-[#0a0a0a] dark:stroke-[#333333]" />
      <path fill="#fafafa" d={DRAWINGS[size]} />
    </svg>
  )
}
