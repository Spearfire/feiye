/** The logo is drawn once for small and once for large, so that its straight edges fall on whole pixels. */
const DRAWINGS = {
  small: { width: 14, height: 18, box: "0 0 14 18", path: "M0 8.3944A8.3944 8.3944 0 0 1 8.3944 0H14A8 5 0 0 1 6 5A7 7 0 0 0 0 8.3944ZM0 18V12A6 6 0 0 1 6 6H11A7 4 0 0 1 4 10V15Z" },
  large: { width: 44, height: 56, box: "0 0 22 28", path: "M0 12.675A12.675 12.675 0 0 1 12.675 0H22A13 8 0 0 1 9 8A11 11 0 0 0 0 12.675ZM0 28V19A9 9 0 0 1 9 10H17A11 6 0 0 1 6 16V24Z" },
}

/** The logo: an F made of two halves of a quill, in the color of the text around it. */
export function Logo({ size, className }: { size: keyof typeof DRAWINGS; className?: string }) {
  const { width, height, box, path } = DRAWINGS[size]
  return (
    <svg viewBox={box} width={width} height={height} role="img" aria-label="Feiye" className={className}>
      <path fill="currentColor" d={path} />
    </svg>
  )
}
