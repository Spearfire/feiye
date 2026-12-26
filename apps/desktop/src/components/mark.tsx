/** App mark: two pages lifting off a spine, a book and a pair of wings, for 页 (page) and 飞 (to fly). */
export function Mark({ className }: { className?: string }) {
  const page = "M30.500 53V31.500A20.500 20.500 0 0 0 10 11V32.500A20.500 20.500 0 0 1 30.500 53Z"
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden>
      <rect width="64" height="64" rx="14" className="fill-foreground" />
      <g className="fill-background">
        <path d={page} />
        <path d={page} transform="matrix(-1 0 0 1 64 0)" />
      </g>
    </svg>
  )
}
