/** App mark: a page in flight, for 飞 (to fly) and 页 (page). */
export function Mark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden>
      <rect width="64" height="64" rx="15" fill="#1e3a6e" />
      <path d="M31 13h13.5L53 21.5 47.2 48a3.6 3.6 0 0 1-3.5 2.8H23.4a2.6 2.6 0 0 1-2.5-3.2l6.7-31.8A3.6 3.6 0 0 1 31 13Z" fill="#f5f8ff" />
      <path d="M44.500 13 43 19.200a1.900 1.900 0 0 0 1.850 2.300H53Z" fill="#9db8ea" />
      <path d="M12.500 24H21M9.500 32H19M12.500 40H17" stroke="#9db8ea" strokeWidth="3" strokeLinecap="round" />
      <path d="M32.500 29.500H42M30.800 37.500H40.300" stroke="#1e3a6e" strokeWidth="3" strokeLinecap="round" />
    </svg>
  )
}
