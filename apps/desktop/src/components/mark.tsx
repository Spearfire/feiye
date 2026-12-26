/** App mark: a page with a folded corner whose lines form a rising, mirrored wave. */
export function Mark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden>
      <rect width="64" height="64" rx="15" fill="#2f6f66" />
      <path d="M18 11h19l11 11v28a3 3 0 0 1-3 3H18a3 3 0 0 1-3-3V14a3 3 0 0 1 3-3Z" transform="translate(.5)" fill="#f4faf8" />
      <path d="M37.5 11v8a3 3 0 0 0 3 3h8Z" fill="#a9d3c8" />
      <path d="M22 35v4M27 31v12M32 27v20M37 31v12M42 35v4" stroke="#2f6f66" strokeWidth="3" strokeLinecap="round" />
    </svg>
  )
}
