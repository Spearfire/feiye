/** The logo: 扉页, drawn in strokes as even and as square as those of Inter. Its frame cuts the feet level. */
export function Wordmark({ className, start }: { className?: string; start?: boolean }) {
  return (
    <svg viewBox="0 0 80 40" preserveAspectRatio={start ? "xMinYMid" : undefined} role="img" aria-label="Feiye" className={className} fill="none" stroke="currentColor" strokeWidth="3.6">
      <path d="M17.6-2 21.6 7.8M.8 42C5 35 6.4 29 6.4 20V7.8H35.2V15.2H6.4M17.4 19V40M27 19V40M9.8 22.8H17.4M9.8 29.3H17.4M9.8 35.8H17.4M27 22.8H37.4M27 29.3H37.4M27 35.8H37.4" />
      <path d="M44 3.4H80M62.8 3.4 60 11.4M49.6 31.4V11.4H74.4V31.4M62 16.4V22.4C62 30.4 57 35.6 44.6 38.2M65.2 31.2 79.2 38.2" />
    </svg>
  )
}
